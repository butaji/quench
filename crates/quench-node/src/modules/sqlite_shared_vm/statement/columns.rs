//! `StatementSync.columns()`: each result column's name, declared type, and the main-database
//! table and column it reads straight from.

use super::*;

/// `columns()`: one object per result column, with the parts the engine reports.
pub(super) fn columns(c: &mut Context<'_>, this: RootId) -> Outcome {
    let index = statement_index(c, this)?;
    let described = with_state(c, |state| {
        let entry = &state.statements[index];
        let connection = state.connection(entry.database).cloned();
        let stmt = &entry.stmt;
        (0..stmt.num_columns())
            .map(|position| {
                let name = stmt.get_column_name(position).into_owned();
                let declared = stmt.get_column_decltype(position);
                (name, declared, origin(connection.as_ref(), stmt, position))
            })
            .collect::<Vec<_>>()
    });
    let mut objects = Vec::with_capacity(described.len());
    for (name, declared, origin) in described {
        objects.push(column_object(c, &name, declared.as_deref(), origin)?);
    }
    c.array_rooted(&objects)
}

/// One column's object: `{ column, database, name, table, type }`.
fn column_object(
    c: &mut Context<'_>,
    name: &str,
    declared: Option<&str>,
    origin: Option<(String, String)>,
) -> Result<RootId, RootedError> {
    let object = c.object_rooted()?;
    let name = c.string_rooted(name);
    let declared = optional_string(c, declared);
    let (column, database, table) = match origin {
        Some((table, column)) => (
            c.string_rooted(&column),
            c.string_rooted("main"),
            c.string_rooted(&table),
        ),
        None => (c.null(), c.null(), c.null()),
    };
    put_pair(
        c,
        object,
        [
            ("column", column),
            ("database", database),
            ("name", name),
            ("table", table),
            ("type", declared),
        ],
    )?;
    Ok(object)
}

/// The main-database table and column that result column `position` reads straight from, as
/// `columns()` reports them. A subquery or an expression has none, and the engine exposes none.
fn origin(
    connection: Option<&Arc<Connection>>,
    stmt: &Statement,
    position: usize,
) -> Option<(String, String)> {
    let program = stmt.get_program();
    let ast::Expr::Column { table, column, .. } = &program.result_columns.get(position)?.expr
    else {
        return None;
    };
    let (_, table_ref) = program.table_references.find_table_by_internal_id(*table)?;
    let table_name = table_ref.get_name();
    if !is_main_table(connection, table_name) {
        return None;
    }
    let column_name = table_ref.get_column_at(*column)?.name.clone()?;
    Some((table_name.to_owned(), column_name))
}

/// Whether `table` is a real table of the main database.
fn is_main_table(connection: Option<&Arc<Connection>>, table: &str) -> bool {
    let Some(connection) = connection else {
        return false;
    };
    connection.with_schema(MAIN_DB_ID, |schema| {
        schema.get_btree_table(NamespaceId::ROOT, table).is_some()
    })
}
