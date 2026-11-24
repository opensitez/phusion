use thiserror::Error;

#[derive(Debug, Error)]
pub enum TranspileError {
    #[error("Parse error in {file}: {message}")]
    ParseError { file: String, message: String },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Code generation error in {file}: {message}")]
    CodegenError { file: String, message: String },

    #[error("No input files found matching pattern: {pattern}")]
    NoInputFiles { pattern: String },
}
