pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not found")]
    NotFound,
    #[error("already exists")]
    Duplicate,
    #[error("not possible in the current state")]
    Conflict,
    #[error("not allowed")]
    Forbidden,
    #[error("an organization must keep at least one owner")]
    LastOwner,
    #[error(transparent)]
    Database(sqlx::Error),
}

impl Error {
    /// Whether the database could not be reached, as opposed to a failed query.
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            Self::Database(
                sqlx::Error::Io(_)
                    | sqlx::Error::PoolTimedOut
                    | sqlx::Error::PoolClosed
                    | sqlx::Error::Tls(_)
            )
        )
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match &error {
            sqlx::Error::RowNotFound => Self::NotFound,
            sqlx::Error::Database(e) if e.is_unique_violation() => Self::Duplicate,
            _ => Self::Database(error),
        }
    }
}
