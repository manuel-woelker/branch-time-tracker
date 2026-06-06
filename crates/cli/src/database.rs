use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::ops::Bound;

pub trait Database: std::fmt::Debug {
    fn store(&mut self, pairs: &[BorrowedKeyValuePair<'_>]) -> DatabaseResult<()>;

    fn get_range(&self, start_key: &str, end_key: &str) -> DatabaseResult<Vec<KeyValuePair>>;
}

pub type DatabaseHandle = Box<dyn Database>;

pub type DatabaseResult<T> = Result<T, DatabaseError>;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct BorrowedKeyValuePair<'a> {
    key: &'a str,
    value: &'a str,
}

impl<'a> BorrowedKeyValuePair<'a> {
    pub fn new(key: &'a str, value: &'a str) -> Self {
        Self { key, value }
    }

    pub fn key(&self) -> &str {
        self.key
    }

    pub fn value(&self) -> &str {
        self.value
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct KeyValuePair {
    key: String,
    value: String,
}

impl KeyValuePair {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DatabaseError {
    InvalidRange { start_key: String, end_key: String },
}

impl Display for DatabaseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            DatabaseError::InvalidRange { start_key, end_key } => write!(
                formatter,
                "invalid database range: start key '{start_key}' is greater than end key '{end_key}'"
            ),
        }
    }
}

impl Error for DatabaseError {}

#[derive(Debug, Clone, Default)]
pub struct InMemoryDatabase {
    pairs: BTreeMap<String, String>,
}

impl InMemoryDatabase {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Database for InMemoryDatabase {
    fn store(&mut self, pairs: &[BorrowedKeyValuePair<'_>]) -> DatabaseResult<()> {
        for pair in pairs {
            self.pairs
                .insert(pair.key().to_owned(), pair.value().to_owned());
        }

        Ok(())
    }

    fn get_range(&self, start_key: &str, end_key: &str) -> DatabaseResult<Vec<KeyValuePair>> {
        if start_key > end_key {
            return Err(DatabaseError::InvalidRange {
                start_key: start_key.to_owned(),
                end_key: end_key.to_owned(),
            });
        }

        Ok(self
            .pairs
            .range::<str, _>((Bound::Included(start_key), Bound::Excluded(end_key)))
            .map(|(key, value)| KeyValuePair::new(key, value))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{BorrowedKeyValuePair, Database, DatabaseError, InMemoryDatabase, KeyValuePair};

    #[test]
    fn stores_slices_of_string_key_value_pairs() {
        let mut database = InMemoryDatabase::new();

        database
            .store(&[
                BorrowedKeyValuePair::new("2026-06-06T09:00:00Z:repo", "start"),
                BorrowedKeyValuePair::new("2026-06-06T10:00:00Z:repo", "switch"),
            ])
            .expect("pairs should store");

        assert_eq!(
            database
                .get_range("2026-06-06", "2026-06-07")
                .expect("range should load"),
            vec![
                KeyValuePair::new("2026-06-06T09:00:00Z:repo", "start"),
                KeyValuePair::new("2026-06-06T10:00:00Z:repo", "switch"),
            ]
        );
    }

    #[test]
    fn overwrites_existing_keys() {
        let mut database = InMemoryDatabase::new();

        database
            .store(&[BorrowedKeyValuePair::new(
                "2026-06-06T09:00:00Z:repo",
                "start",
            )])
            .expect("pair should store");
        database
            .store(&[BorrowedKeyValuePair::new(
                "2026-06-06T09:00:00Z:repo",
                "updated-start",
            )])
            .expect("pair should update");

        assert_eq!(
            database
                .get_range("2026-06-06", "2026-06-07")
                .expect("range should load"),
            vec![KeyValuePair::new(
                "2026-06-06T09:00:00Z:repo",
                "updated-start"
            )]
        );
    }

    #[test]
    fn range_is_start_inclusive_and_end_exclusive() {
        let mut database = InMemoryDatabase::new();

        database
            .store(&[
                BorrowedKeyValuePair::new("a", "before"),
                BorrowedKeyValuePair::new("b", "first"),
                BorrowedKeyValuePair::new("c", "second"),
                BorrowedKeyValuePair::new("d", "after"),
            ])
            .expect("pairs should store");

        assert_eq!(
            database.get_range("b", "d").expect("range should load"),
            vec![
                KeyValuePair::new("b", "first"),
                KeyValuePair::new("c", "second")
            ]
        );
    }

    #[test]
    fn rejects_invalid_ranges() {
        let database = InMemoryDatabase::new();

        let error = database
            .get_range("z", "a")
            .expect_err("invalid range should fail");

        assert_eq!(
            error,
            DatabaseError::InvalidRange {
                start_key: "z".to_owned(),
                end_key: "a".to_owned()
            }
        );
    }
}
