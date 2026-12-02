<?php
/**
 * Cf runtime group: xml — native PHP DOM.
 * Emit rewrites CF members to DOM idioms (documentElement, nodeName, …).
 * Remaining helpers are real operations PHP doesn't express as a single property.
 */
namespace Cf;

function is_xml($v): bool
{
    return $v instanceof \DOMNode;
}

/**
 * @param mixed $v
 */
function as_dom($v): \DOMNode
{
    if ($v instanceof \DOMNode) {
        return $v;
    }
    if (\is_string($v) || \is_numeric($v)) {
        return dom_load_xml((string) $v);
    }
    throw new ExpressionException('Value is not of type xml');
}

/** @deprecated use as_dom */
function as_xml($v): \DOMNode
{
    return as_dom($v);
}

/**
 * Load XML text into a DOMDocument.
 * PHP has no `DOMDocument::parse()` — `loadXML` mutates an instance and returns bool.
 */
function dom_load_xml($xml, $caseSensitive = false): \DOMDocument
{
    $xml = (string) $xml;
    $doc = new \DOMDocument('1.0', 'UTF-8');
    $doc->preserveWhiteSpace = true;
    $prev = \libxml_use_internal_errors(true);
    try {
        $ok = @$doc->loadXML($xml, LIBXML_NONET);
    } finally {
        \libxml_clear_errors();
        \libxml_use_internal_errors($prev);
    }
    if (!$ok || !$doc->documentElement) {
        throw new ExpressionException('Unable to parse XML document');
    }
    if (to_bool($caseSensitive)) {
        $doc->documentURI = 'cf:casesensitive';
    }
    return $doc;
}

/** @deprecated use dom_load_xml */
function xml_parse($xml, $caseSensitive = false): \DOMDocument
{
    return dom_load_xml($xml, $caseSensitive);
}

function xml_format($s): string
{
    return \htmlspecialchars((string) $s, ENT_QUOTES | ENT_XML1, 'UTF-8');
}

function xml_search($xml, $xpath)
{
    $node = as_dom($xml);
    $doc = $node instanceof \DOMDocument ? $node : $node->ownerDocument;
    if (!($doc instanceof \DOMDocument)) {
        throw new ExpressionException('xmlSearch requires an XML document or element');
    }
    $xp = new \DOMXPath($doc);
    $root = $doc->documentElement;
    if ($root) {
        foreach ($xp->query('namespace::*', $root) ?: [] as $ns) {
            if ($ns instanceof \DOMNameSpaceNode && $ns->localName !== 'xml') {
                $prefix = $ns->localName ?: 'ns';
                $xp->registerNamespace($prefix, $ns->nodeValue);
            }
        }
    }
    $ctx = $node instanceof \DOMDocument ? $doc->documentElement : $node;
    $list = @$xp->query((string) $xpath, $ctx ?: $doc);
    $out = [];
    if ($list !== false) {
        foreach ($list as $n) {
            $out[] = $n;
        }
    }
    return new ArrayValue($out);
}

/** documentElement, or the node itself when already an element. @param mixed $node */
function xml_root($node): ?\DOMElement
{
    $node = as_dom($node);
    if ($node instanceof \DOMDocument) {
        return $node->documentElement;
    }
    if ($node instanceof \DOMElement) {
        return $node;
    }
    $doc = $node->ownerDocument;
    return $doc ? $doc->documentElement : null;
}

/** @param mixed $node */
function xml_name($node): string
{
    $node = as_dom($node);
    if ($node instanceof \DOMDocument) {
        $el = $node->documentElement;
        return $el ? $el->nodeName : '';
    }
    return $node->nodeName;
}

/**
 * Direct text/CDATA children only (CF XmlText — not DOM textContent).
 * @param mixed $node
 */
function xml_text($node): string
{
    $node = as_dom($node);
    if ($node instanceof \DOMDocument) {
        $node = $node->documentElement;
        if (!$node) {
            return '';
        }
    }
    if ($node->nodeType === XML_TEXT_NODE || $node->nodeType === XML_CDATA_SECTION_NODE) {
        return (string) $node->nodeValue;
    }
    $out = '';
    foreach ($node->childNodes ?: [] as $child) {
        if ($child->nodeType === XML_TEXT_NODE || $child->nodeType === XML_CDATA_SECTION_NODE) {
            $out .= (string) $child->nodeValue;
        }
    }
    return $out;
}

/** @param mixed $node */
function xml_value($node): string
{
    $node = as_dom($node);
    if ($node instanceof \DOMAttr || $node instanceof \DOMCharacterData) {
        return (string) $node->nodeValue;
    }
    return xml_text($node);
}

/** Single attribute — PHP DOMElement::getAttribute. @param mixed $node */
function xml_attr($node, string $name): string
{
    $node = as_dom($node);
    if ($node instanceof \DOMElement) {
        return $node->getAttribute($name);
    }
    return '';
}

/** Attribute map. Prefer xml_attr() / getAttribute() when the name is known. @param mixed $node */
function xml_attributes($node): Struct
{
    $node = as_dom($node);
    $attrs = new Struct([], xml_case_sensitive($node));
    if ($node instanceof \DOMElement && $node->hasAttributes()) {
        foreach ($node->attributes as $attr) {
            $attrs[$attr->name] = $attr->value;
        }
    }
    return $attrs;
}

function xml_case_sensitive(\DOMNode $node): bool
{
    $doc = $node instanceof \DOMDocument ? $node : $node->ownerDocument;
    return $doc?->documentURI === 'cf:casesensitive';
}

/** Element children only. @param mixed $node */
function xml_children($node): ArrayValue
{
    $node = as_dom($node);
    $kids = [];
    $from = $node instanceof \DOMDocument ? $node->documentElement : $node;
    foreach ($from && $from->childNodes ? $from->childNodes : [] as $child) {
        if ($child->nodeType === XML_ELEMENT_NODE) {
            $kids[] = $child;
        }
    }
    return new ArrayValue($kids);
}

/**
 * Child element with this name (CF `doc.library` / `el.book[2]`).
 * Native DOM has no property-by-tag-name — this is the PHP equivalent.
 */
function xml_child(\DOMNode $node, string $name, int $position = 1): ?\DOMElement
{
    if ($position < 1) {
        throw new ExpressionException('XML child indexes start at 1');
    }
    $caseSensitive = xml_case_sensitive($node);
    $matches = static function (\DOMElement $element) use ($caseSensitive, $name): bool {
        return $caseSensitive ? $element->nodeName === $name || $element->localName === $name
            : \strcasecmp($element->nodeName, $name) === 0 || \strcasecmp($element->localName, $name) === 0;
    };
    if ($node instanceof \DOMDocument) {
        $el = $node->documentElement;
        if ($position === 1 && $el && $matches($el)) {
            return $el;
        }
        return null;
    }
    if ($node instanceof \DOMElement) {
        foreach ($node->childNodes as $child) {
            if ($child->nodeType !== XML_ELEMENT_NODE) {
                continue;
            }
            if ($matches($child) && --$position === 0) {
                return $child;
            }
        }
    }
    return null;
}

/**
 * Runtime fallback for dynamic / untyped access on a DOM node.
 *
 * @return mixed
 */
function xml_get(\DOMNode $node, string $name, $index = null)
{
    $member = match (\strtolower($name)) {
        'xmlroot' => xml_root($node),
        'xmlname' => xml_name($node),
        'xmltext' => xml_text($node),
        'xmlvalue' => xml_value($node),
        'xmlattributes' => xml_attributes($node),
        'xmlchildren' => xml_children($node),
        default => null,
    };
    if ($member === null) {
        return xml_child($node, $name, (int) ($index ?? 1));
    }
    return $index === null ? $member : Access::get($member, $index);
}

/** @deprecated */
function xml_prop($xml, string $name)
{
    return xml_get(as_dom($xml), $name);
}

/** @deprecated use xml_text */
function xml_text_content(\DOMNode $node): string
{
    return xml_text($node);
}

function xml_transform($xml, $xsl)
{
    if (!class_exists('XSLTProcessor')) {
        throw new ExpressionException('xmlTransform requires the PHP XSL extension');
    }
    $doc = $xml instanceof \DOMDocument ? $xml : dom_load_xml($xml);
    $style = new \DOMDocument();
    if (is_string($xsl) && is_file($xsl)) {
        $style->load($xsl);
    } else {
        $style->loadXML(is_string($xsl) ? $xsl : $xsl->saveXML());
    }
    $proc = new \XSLTProcessor();
    $proc->importStylesheet($style);
    $out = $proc->transformToXml($doc);
    if ($out === false) {
        throw new ExpressionException('xmlTransform failed');
    }
    return $out;
}

/** Adobe XmlNew([caseSensitive]) — empty DOMDocument. */
function xml_new($caseSensitive = false): \DOMDocument
{
    $doc = new \DOMDocument('1.0', 'UTF-8');
    $doc->formatOutput = false;
    // caseSensitive retained for Adobe parity (DOM is case-sensitive; CF often lowercases)
    $doc->xmlStandalone = true;
    if ($caseSensitive) {
        // marker for tooling; PHP DOM keeps case as created
        $doc->documentURI = 'cf:casesensitive';
    }
    return $doc;
}

/**
 * Adobe XmlElemNew(xmlDoc, childName [, namespaceURI]) — create element (not appended).
 */
function xml_elem_new($xml, $name, $namespace = null): \DOMElement
{
    $doc = $xml instanceof \DOMDocument ? $xml : as_dom($xml)->ownerDocument ?? as_dom($xml);
    if (!$doc instanceof \DOMDocument) {
        $doc = $doc->ownerDocument;
    }
    $name = (string) $name;
    $ns = $namespace !== null && $namespace !== '' ? (string) $namespace : null;
    if ($ns !== null) {
        $el = $doc->createElementNS($ns, $name);
    } else {
        $el = $doc->createElement($name);
    }
    if ($el === false) {
        throw new ExpressionException('xmlElemNew: invalid element name');
    }
    return $el;
}

/**
 * Adobe XmlChildNew(parent [, childName [, namespaceURI]]) — create + append child.
 */
function xml_child_new($parent, $name = null, $namespace = null): \DOMElement
{
    $node = as_dom($parent);
    $doc = $node instanceof \DOMDocument ? $node : $node->ownerDocument;
    if ($name === null || $name === '') {
        $name = 'NewNode';
    }
    $el = xml_elem_new($doc, $name, $namespace);
    if ($node instanceof \DOMDocument) {
        if ($node->documentElement) {
            $node->documentElement->appendChild($el);
        } else {
            $node->appendChild($el);
        }
    } else {
        $node->appendChild($el);
    }
    return $el;
}

/**
 * Adobe XmlValidate(xml [, validator]) — XSD file/URL or DTD; empty = well-formed check.
 */
function xml_validate($xml, $validator = null): bool
{
    $doc = $xml instanceof \DOMDocument ? $xml : dom_load_xml($xml);
    $prev = \libxml_use_internal_errors(true);
    \libxml_clear_errors();
    $ok = true;
    $v = $validator === null || $validator === '' ? null : (string) $validator;
    if ($v === null) {
        // already parsed = well-formed
        $ok = $doc->documentElement !== null;
    } elseif (\preg_match('/\\.xsd$/i', $v) || \str_contains(\strtolower($v), 'schema')) {
        if (\method_exists($doc, 'schemaValidate')) {
            $ok = @$doc->schemaValidate($v);
        }
    } elseif (\preg_match('/\\.dtd$/i', $v)) {
        // best-effort: validate against embedded/system DTD
        $ok = @$doc->validate();
    } else {
        // treat as XSD path/URL first
        if (\is_file($v) || \preg_match('#^https?://#i', $v)) {
            $ok = @$doc->schemaValidate($v);
        } else {
            $ok = @$doc->schemaValidateSource($v);
        }
    }
    \libxml_clear_errors();
    \libxml_use_internal_errors($prev);
    return (bool) $ok;
}

/** Adobe XmlGetNodeType(xmlNode) — DOM node type name string. */
function xml_get_node_type($node): string
{
    $n = as_dom($node);
    return match ($n->nodeType) {
        XML_ELEMENT_NODE => 'ELEMENT',
        XML_ATTRIBUTE_NODE => 'ATTRIBUTE',
        XML_TEXT_NODE => 'TEXT',
        XML_CDATA_SECTION_NODE => 'CDATA',
        XML_ENTITY_REF_NODE => 'ENTITY_REFERENCE',
        XML_ENTITY_NODE => 'ENTITY',
        XML_PI_NODE => 'PROCESSING_INSTRUCTION',
        XML_COMMENT_NODE => 'COMMENT',
        XML_DOCUMENT_NODE => 'DOCUMENT',
        XML_DOCUMENT_TYPE_NODE => 'DOCUMENT_TYPE',
        XML_DOCUMENT_FRAG_NODE => 'DOCUMENT_FRAGMENT',
        XML_NOTATION_NODE => 'NOTATION',
        default => 'UNKNOWN',
    };
}
