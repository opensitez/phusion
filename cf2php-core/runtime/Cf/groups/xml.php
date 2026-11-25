<?php
/** Cf runtime group: xml — DOMDocument-backed XmlParse / XmlSearch / XmlFormat. */
namespace Cf;

if (!\class_exists(__NAMESPACE__.'\\Xml', false)) {
    /**
     * CF-like XML node/document wrapper.
     * Property access: xmlRoot, xmlName, xmlText, xmlValue, xmlAttributes, xmlChildren, child names.
     */
    class Xml
    {
        /** @var \DOMDocument */
        public $doc;
        /** @var \DOMNode */
        public $node;

        public function __construct(\DOMDocument $doc, \DOMNode $node)
        {
            $this->doc = $doc;
            $this->node = $node;
        }

        public function __get($name)
        {
            return xml_prop($this, (string) $name);
        }

        public function __isset($name)
        {
            try {
                return xml_prop($this, (string) $name) !== null;
            } catch (\Throwable $e) {
                return false;
            }
        }
    }
}

function xml_wrap(\DOMDocument $doc, \DOMNode $node): Xml
{
    return new Xml($doc, $node);
}

function xml_parse($xml): Xml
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
    return xml_wrap($doc, $doc);
}

function xml_format($s): string
{
    return \htmlspecialchars((string) $s, ENT_QUOTES | ENT_XML1, 'UTF-8');
}

function xml_search($xml, $xpath)
{
    if (!($xml instanceof Xml)) {
        throw new ExpressionException('xmlSearch requires an XML document or element');
    }
    $xp = new \DOMXPath($xml->doc);
    // Register in-scope namespaces from the document element so prefixed queries work.
    $root = $xml->doc->documentElement;
    if ($root) {
        foreach ($xp->query('namespace::*', $root) ?: [] as $ns) {
            if ($ns instanceof \DOMNameSpaceNode && $ns->localName !== 'xml') {
                $prefix = $ns->localName ?: 'ns';
                $xp->registerNamespace($prefix, $ns->nodeValue);
            }
        }
    }
    $ctx = $xml->node instanceof \DOMDocument ? $xml->doc->documentElement : $xml->node;
    $list = @$xp->query((string) $xpath, $ctx ?: $xml->doc);
    $out = [];
    if ($list !== false) {
        foreach ($list as $n) {
            $out[] = xml_wrap($xml->doc, $n);
        }
    }
    return new \ArrayObject($out);
}

function xml_prop(Xml $xml, string $name)
{
    $lk = \strtolower($name);
    $node = $xml->node;

    if ($lk === 'xmlroot') {
        $el = $xml->doc->documentElement;
        return $el ? xml_wrap($xml->doc, $el) : null;
    }
    if ($lk === 'xmlname') {
        if ($node instanceof \DOMDocument) {
            $el = $node->documentElement;
            return $el ? $el->nodeName : '';
        }
        return $node->nodeName;
    }
    if ($lk === 'xmltext') {
        return xml_text_content($node);
    }
    if ($lk === 'xmlvalue') {
        if ($node instanceof \DOMAttr || $node instanceof \DOMCharacterData) {
            return (string) $node->nodeValue;
        }
        return xml_text_content($node);
    }
    if ($lk === 'xmlattributes') {
        $attrs = new Struct([]);
        $attrs->caseSensitive = true;
        if ($node instanceof \DOMElement && $node->hasAttributes()) {
            foreach ($node->attributes as $attr) {
                $attrs[$attr->name] = $attr->value;
            }
        }
        return $attrs;
    }
    if ($lk === 'xmlchildren') {
        $kids = [];
        foreach ($node->childNodes ?: [] as $child) {
            if ($child->nodeType === XML_ELEMENT_NODE) {
                $kids[] = xml_wrap($xml->doc, $child);
            }
        }
        return new \ArrayObject($kids);
    }

    // Document: allow root element access by name (`doc.user`).
    if ($node instanceof \DOMDocument) {
        $el = $node->documentElement;
        if ($el && \strcasecmp($el->nodeName, $name) === 0) {
            return xml_wrap($xml->doc, $el);
        }
        // Also try local-name match
        if ($el && \strcasecmp($el->localName, $name) === 0) {
            return xml_wrap($xml->doc, $el);
        }
        return null;
    }

    // Element: first child element with matching name (case-insensitive).
    if ($node instanceof \DOMElement) {
        foreach ($node->childNodes as $child) {
            if ($child->nodeType !== XML_ELEMENT_NODE) {
                continue;
            }
            if (\strcasecmp($child->nodeName, $name) === 0 || \strcasecmp($child->localName, $name) === 0) {
                return xml_wrap($xml->doc, $child);
            }
        }
    }
    return null;
}

/**
 * CF XmlText: concatenated *direct* text/CDATA children only (not nested element text).
 * e.g. `<p>before<b>bold</b>after</p>` → `"beforeafter"`.
 */
function xml_text_content(\DOMNode $node): string
{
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
