use crate::ast::nodes::SourceLocation;
use crate::sourcemap::{SourceMap, SourceMapBuilder};

const INDENT: &str = "    ";

pub struct PhpWriter {
    buf: String,
    indent_level: usize,
    current_line: u32,
    source_map: Option<SourceMapBuilder>,
}

impl PhpWriter {
    pub fn new(source_file: &str, enable_source_map: bool) -> Self {
        Self {
            buf: String::new(),
            indent_level: 0,
            current_line: 0,
            source_map: if enable_source_map {
                Some(SourceMapBuilder::new(source_file))
            } else {
                None
            },
        }
    }

    /// Write a complete line of PHP. `loc` is the CFML origin for the source map;
    /// pass `None` for synthetic lines (e.g. `<?php`, blank separators).
    pub fn writeln(&mut self, s: &str, loc: Option<&SourceLocation>) {
        self.current_line += 1;
        if let Some(sm) = &mut self.source_map {
            sm.record(self.current_line, loc);
        }
        for _ in 0..self.indent_level {
            self.buf.push_str(INDENT);
        }
        self.buf.push_str(s);
        self.buf.push('\n');
    }

    /// Write text without a trailing newline (used to build up a line in parts).
    pub fn write(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    /// Write a blank line (synthetic — no source location).
    pub fn blank_line(&mut self) {
        self.writeln("", None);
    }

    pub fn indent(&mut self) {
        self.indent_level += 1;
    }

    pub fn dedent(&mut self) {
        if self.indent_level > 0 {
            self.indent_level -= 1;
        }
    }

    /// Consume the writer and return the PHP string plus an optional SourceMap.
    pub fn finish(self) -> (String, Option<SourceMap>) {
        let sm = self.source_map.map(|b| b.build());
        (self.buf, sm)
    }

    pub fn current_line(&self) -> u32 {
        self.current_line
    }

    pub fn indent_level(&self) -> usize {
        self.indent_level
    }
}
