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
function dom_load_xml($xml): \DOMDocument
{
    $xml = (string) $xml;
    $doc = new \DOMDocument('1.0', 'UTF-8');
    $doc->preserveWhiteSpace = true;
    $prev = \libxml_use_internal_errors(true);
    $ok = @$doc->loadXML($xml, LIBXML_NONET);
    \libxml_clear_errors();
    \libxml_use_internal_errors($prev);
    if (!$ok || !$doc->documentElement) {
        throw new ExpressionException('Unable to parse XML document');
    }
    return $doc;
}

/** @deprecated use dom_load_xml */
function xml_parse($xml): \DOMDocument
{
    return dom_load_xml($xml);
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
    return new \ArrayObject($out);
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
    $attrs = new Struct([]);
    $attrs->caseSensitive = true;
    if ($node instanceof \DOMElement && $node->hasAttributes()) {
        foreach ($node->attributes as $attr) {
            $attrs[$attr->name] = $attr->value;
        }
    }
    return $attrs;
}

/** Element children only. @param mixed $node */
function xml_children($node): \ArrayObject
{
    $node = as_dom($node);
    $kids = [];
    $from = $node instanceof \DOMDocument ? $node->documentElement : $node;
    foreach ($from && $from->childNodes ? $from->childNodes : [] as $child) {
        if ($child->nodeType === XML_ELEMENT_NODE) {
            $kids[] = $child;
        }
    }
    return new \ArrayObject($kids);
}

/**
 * First child element with this name (CF `doc.library` / `el.book`).
 * Native DOM has no property-by-tag-name — this is the PHP equivalent.
 */
function xml_child(\DOMNode $node, string $name): ?\DOMElement
{
    if ($node instanceof \DOMDocument) {
        $el = $node->documentElement;
        if ($el && (\strcasecmp($el->nodeName, $name) === 0 || \strcasecmp($el->localName, $name) === 0)) {
            return $el;
        }
        return null;
    }
    if ($node instanceof \DOMElement) {
        foreach ($node->childNodes as $child) {
            if ($child->nodeType !== XML_ELEMENT_NODE) {
                continue;
            }
            if (\strcasecmp($child->nodeName, $name) === 0 || \strcasecmp($child->localName, $name) === 0) {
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
function xml_get(\DOMNode $node, string $name)
{
    switch (\strtolower($name)) {
        case 'xmlroot':
            return xml_root($node);
        case 'xmlname':
            return xml_name($node);
        case 'xmltext':
            return xml_text($node);
        case 'xmlvalue':
            return xml_value($node);
        case 'xmlattributes':
            return xml_attributes($node);
        case 'xmlchildren':
            return xml_children($node);
        default:
            return xml_child($node, $name);
    }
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
