//! Reading what a product saved earlier.
//!
//! A product that cannot read its history must say so. An empty list or a zero means that there
//! is nothing, and nothing else. A row that cannot be read is left out, and counted.

use axum::{
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use rusqlite::{types::Type, Connection, Error::FromSqlConversionFailure, Params, Row};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

/// How many rows an answer leaves out because they could not be read. Absent when none.
pub const UNREADABLE_ROWS_HEADER: &str = "x-patchhive-unreadable-rows";
/// The `code` in the answer when history could not be read.
pub const HISTORY_UNAVAILABLE: &str = "history_unavailable";

/// History could not be read. As an answer it is a 503.
#[derive(Debug)]
pub struct HistoryError(anyhow::Error);

pub type HistoryResult<T> = Result<T, HistoryError>;

impl<E: Into<anyhow::Error>> From<E> for HistoryError {
    fn from(error: E) -> Self {
        let error = error.into();
        tracing::error!("could not read history: {error:#}");
        Self(error)
    }
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "History could not be read: {:#}", self.0)
    }
}

impl From<HistoryError> for (StatusCode, Json<Value>) {
    fn from(error: HistoryError) -> Self {
        let body = json!({ "error": error.to_string(), "code": HISTORY_UNAVAILABLE });
        (StatusCode::SERVICE_UNAVAILABLE, Json(body))
    }
}

impl IntoResponse for HistoryError {
    fn into_response(self) -> Response {
        <(StatusCode, Json<Value>)>::from(self).into_response()
    }
}

/// The rows that could be read, and how many could not. As an answer it is a plain list, with
/// [`UNREADABLE_ROWS_HEADER`] when some are missing.
#[derive(Debug, Clone)]
pub struct Rows<T> {
    pub items: Vec<T>,
    pub unreadable: u32,
}

impl<T> From<Vec<T>> for Rows<T> {
    fn from(items: Vec<T>) -> Self {
        Self {
            items,
            unreadable: 0,
        }
    }
}

impl<T: Serialize> IntoResponse for Rows<T> {
    fn into_response(self) -> Response {
        flagged(self.unreadable, self.items)
    }
}

/// `body` as an answer that says how many rows it leaves out.
pub fn flagged(unreadable: u32, body: impl Serialize) -> Response {
    let mut response = Json(body).into_response();
    if unreadable > 0 {
        let headers = response.headers_mut();
        headers.insert(UNREADABLE_ROWS_HEADER, HeaderValue::from(unreadable));
    }
    response
}

/// Every row of a query. A query that fails is an error, also halfway.
pub fn read_rows<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    mut decode: impl FnMut(&Row<'_>) -> anyhow::Result<T>,
) -> HistoryResult<Rows<T>> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query(params)?;
    let mut read = Rows::from(Vec::new());
    while let Some(row) = rows.next()? {
        match decode(row) {
            Ok(item) => read.items.push(item),
            Err(error) => {
                tracing::warn!("left out a row of history that could not be read: {error:#}");
                read.unreadable += 1;
            }
        }
    }
    Ok(read)
}

/// The first row of a query, or nothing when there is none.
pub fn read_one<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    decode: impl FnOnce(&Row<'_>) -> anyhow::Result<T>,
) -> HistoryResult<Option<T>> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query(params)?;
    Ok(rows.next()?.map(decode).transpose()?)
}

/// A column that holds JSON.
pub fn json_column<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(column)?)
        .map_err(|error| FromSqlConversionFailure(column, Type::Text, error.into()))
}

/// A saved result: the JSON in the first column of a query.
pub fn read_saved<T: DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
) -> HistoryResult<Option<T>> {
    read_one(conn, sql, params, |row| Ok(json_column(row, 0)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(conn: &Connection) -> HistoryResult<Rows<i64>> {
        read_rows(conn, "SELECT n FROM runs ORDER BY rowid", [], |row| {
            Ok(row.get(0)?)
        })
    }

    fn table() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE runs (n)").unwrap();
        conn
    }

    #[test]
    fn an_empty_table_is_no_error() {
        let read = numbers(&table()).unwrap();
        assert_eq!((read.items.len(), read.unreadable), (0, 0));
    }

    #[test]
    fn an_unreadable_row_is_counted_and_the_others_stay() {
        let conn = table();
        conn.execute_batch("INSERT INTO runs VALUES (1), ('x'), (3)")
            .unwrap();
        let read = numbers(&conn).unwrap();
        assert_eq!((read.items.clone(), read.unreadable), (vec![1, 3], 1));
        let answer = read.into_response();
        assert_eq!(answer.headers()[UNREADABLE_ROWS_HEADER], "1");
    }

    #[test]
    fn a_missing_table_is_an_error_until_it_is_back() {
        let conn = table();
        conn.execute_batch("ALTER TABLE runs RENAME TO gone")
            .unwrap();
        let answer = numbers(&conn).unwrap_err().into_response();
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        conn.execute_batch("ALTER TABLE gone RENAME TO runs")
            .unwrap();
        numbers(&conn).unwrap();
    }

    /// SQLite can fail in the middle of a list. What came before is not the whole list.
    #[test]
    fn a_query_that_breaks_halfway_is_an_error() {
        let conn = table();
        conn.execute_batch("INSERT INTO runs VALUES (1), (-9223372036854775808)")
            .unwrap();
        let read = read_rows(&conn, "SELECT abs(n) FROM runs", [], |row| {
            Ok(row.get::<_, i64>(0)?)
        });
        assert!(read.is_err());
    }

    #[test]
    fn a_saved_result_is_there_missing_or_broken() {
        let conn = table();
        let saved = |n: &str| {
            read_saved::<Value>(&conn, "SELECT n FROM runs WHERE rowid = ?1", [n]).map_err(|_| ())
        };
        conn.execute_batch("INSERT INTO runs VALUES ('{}'), ('{')")
            .unwrap();
        assert_eq!(saved("1"), Ok(Some(json!({}))));
        assert_eq!(saved("2"), Err(()));
        assert_eq!(saved("3"), Ok(None));
    }
}
