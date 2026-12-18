//! Transaction and savepoint boundaries for a graph write.
//! A failed body rolls back to the boundary that opened it.

use rusqlite::Connection;

pub fn with_savepoint(
    conn: &Connection,
    name: &str,
    work: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    run_sql_boundary(
        conn,
        &format!("SAVEPOINT {name}"),
        &format!("RELEASE {name}"),
        &format!("ROLLBACK TO {name}; RELEASE {name}"),
        work,
    )
}

pub fn with_transaction(
    conn: &Connection,
    work: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    run_sql_boundary(conn, "BEGIN IMMEDIATE", "COMMIT", "ROLLBACK", work)
}

fn run_sql_boundary(
    conn: &Connection,
    begin: &str,
    commit: &str,
    rollback: &str,
    work: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    conn.execute_batch(begin).map_err(|err| err.to_string())?;
    match work(conn) {
        Ok(()) => conn.execute_batch(commit).map_err(|err| err.to_string()),
        Err(err) => {
            let _ = conn.execute_batch(rollback);
            Err(err)
        }
    }
}
