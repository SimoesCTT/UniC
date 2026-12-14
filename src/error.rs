use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError(pub String);

impl CompileError {
    pub fn new(msg: impl Into<String>) -> Self {
        CompileError(msg.into())
    }
    pub fn at(line: usize, col: usize, msg: impl Into<String>) -> Self {
        CompileError(format!("{}:{}: {}", line, col, msg.into()))
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CompileError {}

pub type Result<T> = std::result::Result<T, CompileError>;
