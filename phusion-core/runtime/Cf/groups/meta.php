<?php
/**
 * Cf runtime group: meta — Reflection-based component metadata for WireBox interop.
 * Prefer PHP Reflection + optional PHP 8 attributes (+ config/di.php). No JSON class consts.
 */
namespace Cf;

/** Optional CF display/hint/access extras as native PHP attributes. */
#[\Attribute(\Attribute::TARGET_CLASS | \Attribute::TARGET_METHOD | \Attribute::TARGET_PROPERTY | \Attribute::TARGET_PARAMETER)]
final class MetaAttr
{
    public function __construct(
        public readonly ?string $displayName = null,
        public readonly ?string $hint = null,
        public readonly ?string $access = null,
        public readonly ?string $roles = null,
        public readonly ?string $returnType = null,
        public readonly ?bool $output = null,
        public readonly ?bool $required = null,
        public readonly ?bool $async = null,
        /** Extra CF param/component attrs Reflection cannot express (restargsource, …). */
        public readonly ?array $attrs = null,
        public readonly bool $declaredProperties = false,
    ) {}
}

/** Map PHP FQCN → CF dotted name under App\. */
function component_cf_name($fqcn): string
{
    $n = \ltrim((string) $fqcn, '\\');
    if (\stripos($n, 'App\\') === 0) {
        $n = logical_component_class(\substr($n, 4));
    }
    return \str_replace('\\', '.', $n);
}

/** Read Cf\MetaAttr from a reflective element. */
function meta_attr_of(\Reflector $r): MetaAttr
{
    if (!\method_exists($r, 'getAttributes')) {
        return new MetaAttr();
    }
    $attrs = $r->getAttributes(MetaAttr::class);
    if (!$attrs) {
        return new MetaAttr();
    }
    return $attrs[0]->newInstance();
}

/** Optional legacy `__CF_META` JSON (migration only). */
function component_meta_const(\ReflectionClass $rc): ?array
{
    if (!$rc->hasConstant('__CF_META')) {
        return null;
    }
    $c = $rc->getReflectionConstant('__CF_META');
    if (!$c || $c->getDeclaringClass()->getName() !== $rc->getName()) {
        return null;
    }
    $d = \json_decode((string) $c->getValue(), true);
    return \is_array($d) ? $d : null;
}

/** Decoded JSON / array → CF Struct (assoc) / ArrayValue (list). */
function component_meta_value($v)
{
    if (!\is_array($v)) {
        return $v;
    }
    if (\array_is_list($v)) {
        return new ArrayValue(\array_map(__NAMESPACE__ . '\\component_meta_value', $v));
    }
    $out = new Struct();
    foreach ($v as $k => $x) {
        $out[$k] = component_meta_value($x);
    }
    return $out;
}

/** Load config/di.php overlay keyed by FQCN (singleton, custom WireBox keys). */
function component_di_overlay(string $fqcn): array
{
    static $cache = null;
    if ($cache === null) {
        $cache = [];
        $root = \class_exists(Config::class, false)
            ? Config::appRoot()
            : (string) ($GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : \getcwd()));
        $path = \rtrim($root, "/\\") . DIRECTORY_SEPARATOR . 'config' . DIRECTORY_SEPARATOR . 'di.php';
        if (\is_file($path)) {
            $data = include $path;
            if (\is_array($data)) {
                foreach ($data as $k => $v) {
                    $cache[\ltrim((string) $k, '\\')] = \is_array($v) ? $v : [];
                }
            }
        }
    }
    $key = \ltrim($fqcn, '\\');
    return $cache[$key] ?? $cache['\\' . $key] ?? [];
}

/**
 * Build WireBox/Adobe-shaped component metadata from Reflection (+ optional di.php).
 */
final class ComponentMeta
{
    public static function of(\ReflectionClass $rc): Struct
    {
        return component_metadata($rc);
    }

    public static function forName(string $name): Struct
    {
        return get_metadata($name);
    }
}

function component_metadata(\ReflectionClass $rc): Struct
{
    // Lazy ORM associations are generated subclasses. Their CF metadata belongs to the entity.
    if (\is_subclass_of($rc->getName(), \Doctrine\Persistence\Proxy::class) && ($entity = $rc->getParentClass())) {
        $rc = $entity;
    }

    $name = component_cf_name($rc->getName());
    $legacy = component_meta_const($rc);
    $di = component_di_overlay($rc->getName());
    $declaresMemberOffsets = \in_array(ComponentMembers::class, $rc->getTraitNames(), true);

    $functions = [];
    if ($legacy !== null && isset($legacy['functions'])) {
        foreach ($legacy['functions'] as $f) {
            $functions[] = component_meta_value($f);
        }
    } else {
        foreach ($rc->getMethods(\ReflectionMethod::IS_PUBLIC | \ReflectionMethod::IS_PROTECTED | \ReflectionMethod::IS_PRIVATE) as $m) {
            if ($m->getDeclaringClass()->getName() !== $rc->getName() || \strpos($m->getName(), '__') === 0) {
                continue;
            }
            if ($declaresMemberOffsets && \in_array($m->getName(), ['offsetExists', 'offsetGet', 'offsetSet', 'offsetUnset'], true)) {
                continue;
            }
            $attr = meta_attr_of($m);
            $access = $attr->access ?? ($m->isPrivate() ? 'private' : ($m->isProtected() ? 'private' : 'public'));
            // CF private methods are often emitted as PHP protected; attribute or protected → private for CF meta.
            if ($access === 'protected' && ($attr->access ?? null) === null) {
                $access = 'private';
            }
            $params = [];
            foreach ($m->getParameters() as $p) {
                if ($p->getName() === 'arguments' || $p->isVariadic()) {
                    continue;
                }
                $pa = meta_attr_of($p);
                $pm = [
                    'name' => $p->getName(),
                    'required' => $pa->required ?? !$p->isOptional(),
                ];
                if ($pa->returnType !== null) {
                    $pm['type'] = $pa->returnType;
                } else {
                    $t = $p->getType();
                    if ($t instanceof \ReflectionNamedType && !$t->isBuiltin()) {
                        $pm['type'] = component_cf_name($t->getName());
                    } elseif ($t instanceof \ReflectionNamedType) {
                        $php = $t->getName();
                        $pm['type'] = match ($php) {
                            'int', 'float' => 'numeric',
                            'bool' => 'boolean',
                            'string' => 'string',
                            'array' => 'array',
                            default => $php,
                        };
                    } else {
                        $pm['type'] = 'any';
                    }
                }
                if ($pa->hint !== null) {
                    $pm['hint'] = $pa->hint;
                }
                $params[] = new Struct($pm + ($pa->attrs ?? []));
            }
            $ret = $attr->returnType ?? 'any';
            $rt = $m->getReturnType();
            if ($ret === 'any' && $rt instanceof \ReflectionNamedType) {
                $php = $rt->getName();
                $ret = match ($php) {
                    'int', 'float' => 'numeric',
                    'bool' => 'boolean',
                    'string' => 'string',
                    'array' => 'array',
                    'mixed', 'void' => 'any',
                    default => $php,
                };
            }
            $fn = new Struct([
                'name' => $m->getName(),
                'access' => $access,
                'returntype' => $ret,
                'parameters' => new ArrayValue($params),
            ]);
            if ($attr->displayName !== null) {
                $fn['displayname'] = $attr->displayName;
            }
            if ($attr->hint !== null) {
                $fn['hint'] = $attr->hint;
            }
            if ($attr->roles !== null) {
                $fn['roles'] = $attr->roles;
            }
            if ($m->isStatic()) {
                $fn['static'] = true;
            }
            foreach ($attr->attrs ?? [] as $key => $value) {
                if (!isset($fn[$key])) {
                    $fn[$key] = $value;
                }
            }
            $functions[] = $fn;
        }
    }

    $classAttr = meta_attr_of($rc);
    $properties = [];
    if ($legacy !== null && isset($legacy['properties'])) {
        foreach ($legacy['properties'] as $p) {
            $properties[] = component_meta_value($p);
        }
    } else {
        // Constructor promoted / typed deps → inject-like property entries for WireBox.
        $ctor = $rc->getConstructor();
        if ($ctor && !$classAttr->declaredProperties) {
            foreach ($ctor->getParameters() as $p) {
                if ($p->getName() === 'args' || $p->isVariadic()) {
                    continue;
                }
                $entry = ['name' => $p->getName(), 'type' => 'any'];
                $t = $p->getType();
                if ($t instanceof \ReflectionNamedType && !$t->isBuiltin()) {
                    $entry['type'] = component_cf_name($t->getName());
                    $entry['inject'] = component_cf_name($t->getName());
                } elseif ($t instanceof \ReflectionNamedType) {
                    $entry['type'] = $t->getName();
                }
                $properties[] = new Struct($entry);
            }
        }
        foreach ($rc->getProperties() as $p) {
            if ($p->isStatic() || $p->getDeclaringClass()->getName() !== $rc->getName() || $p->getName() === 'variables') {
                continue;
            }
            if ($classAttr->declaredProperties && !$p->getAttributes(MetaAttr::class)) {
                continue;
            }
            // Skip if already covered by ctor param of same name.
            $skip = false;
            foreach ($properties as $existing) {
                if (\strcasecmp((string) $existing['name'], $p->getName()) === 0) {
                    $skip = true;
                    break;
                }
            }
            if ($skip) {
                continue;
            }
            $pa = meta_attr_of($p);
            $entry = ['name' => $p->getName()];
            if ($pa->returnType !== null) {
                $entry['type'] = $pa->returnType;
            } else {
                $t = $p->getType();
                if ($t instanceof \ReflectionNamedType) {
                    $php = $t->isBuiltin() ? $t->getName() : component_cf_name($t->getName());
                    $entry['type'] = match ($php) {
                        'int', 'float' => 'numeric',
                        'bool' => 'boolean',
                        'mixed' => 'any',
                        default => $php,
                    };
                } else {
                    $entry['type'] = 'any';
                }
            }
            if ($pa->hint !== null) {
                $entry['hint'] = $pa->hint;
            }
            if ($pa->required !== null) {
                $entry['required'] = $pa->required;
            }
            if ($p->hasDefaultValue()) {
                $dv = $p->getDefaultValue();
                if (\is_scalar($dv) || ($dv === null && !$classAttr->declaredProperties)) {
                    $entry['default'] = $dv === null ? '' : (string) $dv;
                }
            }
            $properties[] = new Struct($entry + ($pa->attrs ?? []));
        }
    }

    $implements = [];
    foreach ($rc->getInterfaceNames() as $i) {
        if ($i === \ArrayAccess::class && $rc->getAttributes(MetaAttr::class) !== []) {
            continue;
        }
        $implements[] = component_cf_name($i);
    }

    $path = $rc->getFileName() ?: '';
    $md = new Struct([
        'name' => $name,
        'fullname' => $name,
        'path' => $path,
        'type' => $rc->isInterface() ? 'interface' : 'component',
        'functions' => new ArrayValue($functions),
        'properties' => new ArrayValue($properties),
        'implements' => new ArrayValue($implements),
    ]);
    if ($classAttr->displayName !== null) {
        $md['displayname'] = $classAttr->displayName;
    }
    if ($classAttr->hint !== null) {
        $md['hint'] = $classAttr->hint;
    }
    foreach ($classAttr->attrs ?? [] as $key => $value) {
        if (!isset($md[$key])) {
            $md[$key] = $value;
        }
    }

    if ($legacy !== null) {
        foreach ($legacy as $k => $v) {
            if (\in_array($k, ['functions', 'properties', 'implements', 'name', 'fullname', 'type'], true)) {
                continue;
            }
            $md[$k] = component_meta_value($v);
        }
    }
    foreach ($di as $k => $v) {
        $lk = \strtolower((string) $k);
        if ($lk === 'singleton' && (to_bool($v) || $v === true || $v === 'true')) {
            $md['singleton'] = true;
        } else {
            $md[$k] = $v;
        }
    }

    $parent = $rc->getParentClass();
    if ($parent) {
        $md['extends'] = component_metadata($parent);
    } elseif (!$rc->isInterface() && $classAttr->declaredProperties && !isset($md['extends'])) {
        // ColdFusion reports its implicit component base in the metadata chain.
        $md['extends'] = new Struct([
            'name' => 'WEB-INF.cftags.component',
            'fullname' => 'WEB-INF.cftags.component',
            'path' => '/WEB-INF/cftags/component.cfc',
            'type' => 'component',
            'functions' => new ArrayValue(),
            'properties' => new ArrayValue(),
        ]);
    }
    return $md;
}

/** getMetaData(obj) / getComponentMetaData("pkg.Name") via reflection. */
function get_metadata($objOrName)
{
    if (\function_exists(__NAMESPACE__ . '\\is_query') && is_query($objOrName)) {
        $out = [];
        $types = $objOrName['types'] ?? [];
        foreach (($objOrName['columns'] ?? []) as $c) {
            $type = $types[\strtolower($c)] ?? 'varchar';
            $out[] = new Struct([
                'name' => $c,
                'typeName' => \strtoupper((string) $type),
                'isCaseSensitive' => !query_type_is_numeric($type),
            ]);
        }
        return $out;
    }
    if (\is_object($objOrName)) {
        if ($objOrName instanceof \Closure) {
            $method = new \ReflectionFunction($objOrName);
            $attr = meta_attr_of($method);
            $params = [];
            foreach ($method->getParameters() as $param) {
                if ($param->isVariadic()) {
                    continue;
                }
                $pa = meta_attr_of($param);
                $entry = [
                    'name' => $param->getName(),
                    'required' => $pa->required ?? !$param->isOptional(),
                    'type' => $pa->returnType ?? 'any',
                ];
                if ($pa->hint !== null) {
                    $entry['hint'] = $pa->hint;
                }
                $params[] = new Struct($entry + ($pa->attrs ?? []));
            }
            return new Struct([
                'name' => $method->getName(),
                'access' => $attr->access ?? 'public',
                'returntype' => $attr->returnType ?? 'any',
                'parameters' => new ArrayValue($params),
            ] + ($attr->attrs ?? []));
        }
        if ($objOrName instanceof ArrayValue) {
            return new Struct(['name' => \get_class($objOrName), 'type' => 'object']);
        }
        return component_metadata(new \ReflectionObject($objOrName));
    }
    $name = (string) $objOrName;
    $cls = find_class($name);
    if (!\class_exists($cls, false) && !\interface_exists($cls, false)) {
        if (!load_component($name)) {
            throw new Exception('Object', 'Cannot find component ' . $name);
        }
        $cls = find_class($name);
    }
    if (!\class_exists($cls, false) && !\interface_exists($cls, false)) {
        throw new Exception('Object', 'Component class not defined: ' . $name);
    }
    return component_metadata(new \ReflectionClass($cls));
}

/** Catalogue of mapped CF builtins (best-effort; for tooling). */
function get_function_list(): Struct
{
    static $list = null;
    if ($list !== null) {
        return $list;
    }
    $names = [
        'arrayLen', 'arrayNew', 'structNew', 'structKeyExists', 'listLen', 'listFirst',
        'uCase', 'lCase', 'trim', 'len', 'dateFormat', 'now', 'createObject',
        'getComponentMetaData', 'getMetaData', 'isNull', 'isDefined', 'duplicate',
    ];
    $out = new Struct();
    foreach ($names as $n) {
        $out[$n] = true;
    }
    $list = $out;
    return $list;
}
