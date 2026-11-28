#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CalcError {
    #[error("unknown calculator '{0}'")]
    Unknown(String),
    #[error("{0}")]
    Invalid(String),
}
