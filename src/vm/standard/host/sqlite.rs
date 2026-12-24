//! Connections are scoped to an execution. Only bound scalar values cross
//! the SQL boundary. Limit both query work and materialized rows.
use super::*;
use rusqlite::{
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit::*,
    params_from_iter,
    types::{Value as Sql, ValueRef},
    Connection, OpenFlags,
};
use serde_json::Value as Data;

fn error(e: impl std::fmt::Display) -> String {
    format!("SQLite: {e}")
}

pub(super) fn open(name: &str) -> Result<Reply> {
    let db = if name == ":memory:" {
        Connection::open_in_memory()
    } else {
        let path = files::path(name).map_err(error)?;
        for suffix in ["-journal", "-wal", "-shm"] {
            files::path(&format!("{name}{suffix}")).map_err(error)?;
        }
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )
    }
    .map_err(error)?;
    db.busy_timeout(Duration::from_secs(2)).map_err(error)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-1024;")
        .map_err(error)?;
    for (limit, max) in [
        (SQLITE_LIMIT_LENGTH, MAX_BYTES as i32),
        (SQLITE_LIMIT_COLUMN, 128),
        (SQLITE_LIMIT_VARIABLE_NUMBER, 256),
        (SQLITE_LIMIT_SQL_LENGTH, 65536),
        (SQLITE_LIMIT_ATTACHED, 0),
        (SQLITE_LIMIT_VDBE_OP, 100000),
    ] {
        db.set_limit(limit, max).map_err(error)?;
    }
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } | AuthAction::Pragma { .. } => {
            Authorization::Deny
        }
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }));
    Ok(Reply::Open(Resource::Database(Arc::new(Mutex::new(db)))))
}

pub(super) fn parameters(data: &Data, limits: &mut Limits) -> Result<Vec<Sql>> {
    let items = data
        .as_array()
        .ok_or("expected a JSON array of SQL parameters")?;
    if items.len() > 256 {
        return Err("too many SQL parameters".into());
    }
    let mut bytes = 0;
    items
        .iter()
        .map(|item| {
            Ok(match item {
                Data::Null => Sql::Null,
                Data::Bool(b) => Sql::Integer(i64::from(*b)),
                Data::String(s) => {
                    bytes += s.len();
                    if bytes > MAX_BYTES {
                        return Err("SQL parameters exceed 1 MiB".into());
                    }
                    work(limits, s.len())?;
                    Sql::Text(s.clone())
                }
                Data::Number(n) if n.is_f64() => Sql::Real(n.as_f64().unwrap()),
                Data::Number(n) => Sql::Integer(n.as_i64().ok_or("SQL integer out of range")?),
                _ => return Err("expected a scalar SQL parameter".into()),
            })
        })
        .collect()
}

pub(super) fn run(db: &Connection, sql: &str, params: Vec<Sql>, query: bool) -> Result<Reply> {
    let start = Instant::now();
    let mut remaining = 10000;
    db.progress_handler(
        1000,
        Some(move || {
            remaining -= 1;
            remaining <= 0 || start.elapsed() >= TIMEOUT
        }),
    );
    let mut stmt = db.prepare_cached(sql).map_err(error)?;
    let params = params_from_iter(params);
    if !query {
        if stmt.column_count() != 0 {
            return Err("use Query for statements that return rows".into());
        }
        let before = db.total_changes();
        let changed = stmt.execute(params).map_err(error)?;
        return Ok(Reply::Count(if before == db.total_changes() {
            0
        } else {
            changed as i64
        }));
    }
    if !stmt.readonly() || stmt.column_count() == 0 {
        return Err("Query requires a read-only statement with columns".into());
    }
    let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err("duplicate SQL column name, use AS to name each column".into());
        }
    }
    let mut rows = stmt.query(params).map_err(error)?;
    let mut results = Vec::new();
    let mut bytes = 0;
    while let Some(row) = rows.next().map_err(error)? {
        if results.len() >= 10000 {
            return Err("SQLite result exceeds 10000 rows".into());
        }
        let mut fields = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            let value = row.get_ref(i).map_err(error)?;
            bytes += name.len()
                + 64
                + match value {
                    ValueRef::Text(s) => s.len(),
                    _ => 0,
                };
            if bytes > 4 * MAX_BYTES {
                return Err("SQLite result exceeds 4 MiB".into());
            }
            let data = match value {
                ValueRef::Null => Data::Null,
                ValueRef::Integer(n) => n.into(),
                ValueRef::Real(n) => serde_json::Number::from_f64(n)
                    .ok_or("non-finite SQL number")?
                    .into(),
                ValueRef::Text(s) => std::str::from_utf8(s).map_err(error)?.into(),
                ValueRef::Blob(_) => return Err("use hex() to read blob columns".into()),
            };
            fields.insert(name.clone(), data);
        }
        results.push(Data::Object(fields));
    }
    Ok(Reply::Data(Data::Array(results)))
}
