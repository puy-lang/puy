//! The SQLite connections of `Puy.Data.Sqlite` (`docs/spec/stdlib/Puy.Data.Sqlite/README.md`):
//! each connection lives on a lane of its own (`docs/design/data.md` 5.1). The functions give
//! SQLite's errors back as a result record, and the Pascal unit raises the exception of
//! `Puy.Data` that fits (an extension cannot raise a class of a Pascal unit).
//!
//! A database file of the program's file system (`puy-fs`, `docs/design/data.md` 7.2) sends its
//! VFS's operations to the Pascal side: a waited function then gives the next request in
//! `Request`, which the Pascal unit carries out on its `IFileSystem` and answers with `Answer`.
//!
//! A deadline or a cancel gives up the operation waited for (`cancel = "drop"`): its statement
//! is stopped on the lane at once (`docs/design/data.md` 5.2). Rolling back and closing run to
//! their end (`cancel = "complete"`), as they put the connection back in order.

#[cfg(feature = "sqlite")]
#[path = "../puy_data_sqlite/enabled.rs"]
mod enabled;
#[cfg(feature = "sqlite")]
#[path = "../puy_data_sqlite/session.rs"]
mod session;
#[cfg(feature = "sqlite")]
#[path = "../puy_data_sqlite/vfs.rs"]
mod vfs;

#[puy_ext::pascal_module(unit = "Puy.Data.Sqlite.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;

    #[cfg(feature = "sqlite")]
    use super::enabled::{OpenOptions, SqlValue};
    #[cfg(feature = "sqlite")]
    use super::session;
    #[cfg(feature = "sqlite")]
    use super::vfs::Answer;

    /// What an operation gave: `Code` 0, or SQLite's primary and extended result codes and the
    /// message of the error.
    #[pascal_record(name = "TSqliteNativeResult")]
    #[derive(Default)]
    pub struct NativeResult {
        pub code: i32,
        pub extended_code: i32,
        pub message: String,
        /// The statement `Prepare` made.
        pub id: i64,
        pub param_count: i32,
        pub changes: i64,
        pub last_insert_id: i64,
        /// What `InTransaction` asked.
        pub in_transaction: bool,
        /// A request of the VFS of `puy-fs` to carry out (0: none, the operation has ended):
        /// 1 open, 2 read, 3 write, 4 truncate, 5 sync, 6 size, 7 close, 8 delete, 9 access.
        pub request: i32,
        /// The file of the request (the number `Open` gave it).
        pub file_id: i64,
        pub path: String,
        /// SQLite's open flags.
        pub flags: i32,
        pub offset: i64,
        /// The bytes to read, or the size to truncate to.
        pub size: i64,
        /// The bytes to write.
        pub data: Vec<u8>,
    }

    #[cfg(not(feature = "sqlite"))]
    fn unavailable<T>() -> Result<T, PasError> {
        Err(PasError::new(
            "ENotSupportedException",
            "SQLite is not available on this platform",
        ))
    }

    /// Whether the connection string names an in-memory database (`:memory:`, or a `file:`
    /// URI with the name `:memory:` or `mode=memory`).
    #[pascal_function]
    pub fn is_memory_database(path: &str) -> bool {
        #[cfg(feature = "sqlite")]
        return session::is_memory(path);
        #[cfg(not(feature = "sqlite"))]
        {
            path == ":memory:"
        }
    }

    /// The host's file system: 0 none, 1 the OS's, 2 another (an embedder's), which a database
    /// file is opened on through `TFileSystem.Host` (`docs/design/data.md` 7.1).
    #[pascal_function]
    pub fn host_file_system(ctx: &mut CallCtx<'_>) -> i32 {
        match ctx.host().fs() {
            Err(_) => 0,
            Ok(fs) if fs.is_native_os() => 1,
            Ok(_) => 2,
        }
    }

    /// Whether the host has threads to run work on (`HostSet::offload`), which a database file
    /// of the program's file system needs to go through `puy-fs`; without them (the browser) it
    /// is read whole and written back (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.2).
    #[pascal_function]
    pub fn host_has_threads(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().offload.is_some()
    }

    /// One connection to a database and its statements, by the numbers `Prepare` gives them.
    #[pascal_class(name = "TSqliteNativeConnection")]
    pub struct Connection {
        #[cfg(feature = "sqlite")]
        inner: session::Session,
    }

    // Keep identical Pascal signatures (and thus the same extension fingerprint) on all targets.
    #[pascal_methods]
    #[cfg_attr(not(feature = "sqlite"), allow(unused_variables))]
    impl Connection {
        /// Starts the connection's lane (opens nothing yet).
        #[pascal_constructor]
        pub fn create(ctx: &mut CallCtx<'_>) -> Result<Self, PasError> {
            #[cfg(feature = "sqlite")]
            return Ok(Self {
                inner: session::Session::new(ctx)?,
            });
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Opens the database. `journal_mode` empty keeps the database's; `fetch_rows` and
        /// `fetch_bytes` bound a batch of rows. `fs`: the files go through the Pascal side
        /// (`puy-fs`). `in_memory`: the database is `image` (the bytes of the file the Pascal
        /// side read; empty for a new one) in memory, which grows to `limit` bytes at most and
        /// is taken out after each commit (`ssInMemory`; `TakeImage`).
        #[pascal_function(cancel = "drop")]
        #[allow(clippy::too_many_arguments)]
        pub fn open(
            &mut self,
            ctx: &mut CallCtx<'_>,
            path: &str,
            read_only: bool,
            create: bool,
            busy_timeout_ms: i64,
            foreign_keys: bool,
            journal_mode: &str,
            fetch_rows: i32,
            fetch_bytes: i32,
            fs: bool,
            in_memory: bool,
            image: &[u8],
            limit: i32,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.open(ctx, path, OpenOptions {
                read_only,
                create,
                busy_timeout: std::time::Duration::from_millis(
                    u64::try_from(busy_timeout_ms).unwrap_or(0),
                ),
                foreign_keys,
                journal_mode: (!journal_mode.is_empty()).then(|| journal_mode.to_owned()),
                fetch_rows: usize::try_from(fetch_rows).unwrap_or(1),
                fetch_bytes: usize::try_from(fetch_bytes).unwrap_or(1),
                in_memory: None,
            }, fs, in_memory.then(|| (image.to_vec(), i64::from(limit))));
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Prepares a statement: its number in `Id` and the number of its placeholders.
        #[pascal_function(cancel = "drop")]
        pub fn prepare(
            &mut self,
            ctx: &mut CallCtx<'_>,
            sql: &str,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.prepare(ctx, sql);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// The binds keep the value for the next `Execute` or `Query` of the statement: by
        /// `index` (from 1) when `name` is empty, else by `name` without its prefix.
        #[pascal_function]
        pub fn bind_null(&mut self, id: i64, index: i32, name: &str) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.bind(id, index, name, SqlValue::Null);
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn bind_int64(&mut self, id: i64, index: i32, name: &str, value: i64) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.bind(id, index, name, SqlValue::Integer(value));
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn bind_double(&mut self, id: i64, index: i32, name: &str, value: f64) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.bind(id, index, name, SqlValue::Float(value));
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn bind_text(&mut self, id: i64, index: i32, name: &str, value: &str) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.bind(id, index, name, SqlValue::Text(value.to_owned()));
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn bind_blob(&mut self, id: i64, index: i32, name: &str, value: &[u8]) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.bind(id, index, name, SqlValue::Blob(value.to_vec()));
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Runs the statement to its end: `Changes` and `LastInsertId`.
        #[pascal_function(cancel = "drop")]
        pub fn execute(
            &mut self,
            ctx: &mut CallCtx<'_>,
            id: i64,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.execute(ctx, id);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Starts the statement and reads its columns and its first batch of rows.
        #[pascal_function(cancel = "drop")]
        pub fn query(
            &mut self,
            ctx: &mut CallCtx<'_>,
            id: i64,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.query(ctx, id);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Reads the next batch of rows of a query.
        #[pascal_function(cancel = "drop")]
        pub fn fetch(
            &mut self,
            ctx: &mut CallCtx<'_>,
            id: i64,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.fetch(ctx, id);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Forgets the bindings and the rows (ending a query whose rows were not all read).
        #[pascal_function]
        pub fn reset(&mut self, id: i64) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.reset(id);
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn finalize(&mut self, id: i64) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.finalize(id);
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Runs SQL that gives no rows to read (`BEGIN`, `COMMIT`, a `PRAGMA`).
        #[pascal_function(cancel = "drop")]
        pub fn exec_sql(
            &mut self,
            ctx: &mut CallCtx<'_>,
            sql: &str,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.exec_sql(ctx, sql);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Rolls back the open transaction (nothing when SQLite has rolled it back already).
        #[pascal_function(cancel = "complete")]
        pub fn rollback(
            &mut self,
            ctx: &mut CallCtx<'_>,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.rollback(ctx);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Puts a rollback of the open transaction on the lane without waiting (after an
        /// operation of the transaction was given up), with `PRAGMA query_only = OFF` when
        /// `query_only_off`.
        #[pascal_function]
        pub fn rollback_later(&mut self, query_only_off: bool) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.rollback_later(query_only_off);
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Whether a transaction is open once the operations put on the lane before are done
        /// (`InTransaction` of the result).
        #[pascal_function(cancel = "complete")]
        pub fn in_transaction(
            &mut self,
            ctx: &mut CallCtx<'_>,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.in_transaction(ctx);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Finalizes the statements and closes the connection, waiting until it is closed.
        #[pascal_function(cancel = "complete")]
        pub fn close(
            &mut self,
            ctx: &mut CallCtx<'_>,
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.close(ctx);
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Answers the request of `puy-fs` the result gave (`code` 0 done, 1 failed, 2 failed
        /// for a missing file; a size or whether a file exists in `value`, the bytes read in
        /// `data`), and waits for the next request or the end of the operation.
        #[pascal_function(cancel = "drop")]
        pub fn answer(
            &mut self,
            ctx: &mut CallCtx<'_>,
            code: i32,
            value: i64,
            data: &[u8],
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.answer(ctx, Answer {
                code,
                value,
                data: data.to_vec(),
            });
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// `Answer` for an operation that runs to its end (`Rollback`, `Close`,
        /// `InTransaction`; `cancel = "complete"`): a deadline or a cancel does not stop its
        /// wait, so that the connection is put back in order.
        #[pascal_function(cancel = "complete")]
        pub fn answer_to_end(
            &mut self,
            ctx: &mut CallCtx<'_>,
            code: i32,
            value: i64,
            data: &[u8],
        ) -> impl Future<Output = Result<NativeResult, PasError>> + 'static {
            #[cfg(feature = "sqlite")]
            return self.inner.answer(ctx, Answer {
                code,
                value,
                data: data.to_vec(),
            });
            #[cfg(not(feature = "sqlite"))]
            std::future::ready(unavailable())
        }

        /// Gives up the operation whose request the Pascal side could not carry out (an
        /// exception other than `EInOutError`): the request fails and the operation stops.
        #[pascal_function]
        pub fn abandon(&mut self) -> Result<(), PasError> {
            #[cfg(feature = "sqlite")]
            return {
                self.inner.abandon();
                Ok(())
            };
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Whether a commit has left the database to write back (`ssInMemory`).
        #[pascal_function]
        pub fn has_image(&self) -> Result<bool, PasError> {
            #[cfg(feature = "sqlite")]
            return Ok(self.inner.has_image());
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// The database to write back that the last commit left (`ssInMemory`), and forgets it.
        #[pascal_function]
        pub fn take_image(&mut self) -> Result<Vec<u8>, PasError> {
            #[cfg(feature = "sqlite")]
            return Ok(self.inner.take_image());
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn column_count(&self, id: i64) -> Result<i32, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.column_count(id);
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn column_name(&self, id: i64, index: i32) -> Result<String, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.column_name(id, index);
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// The rows of the batch read last.
        #[pascal_function]
        pub fn row_count(&self, id: i64) -> Result<i32, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.row_count(id);
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// Whether the query has no rows after the batch read last.
        #[pascal_function]
        pub fn done(&self, id: i64) -> Result<bool, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.done(id);
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        /// The kind of a value of the batch, as `TDbValueKind` numbers it.
        #[pascal_function]
        pub fn value_kind(&self, id: i64, row: i32, column: i32) -> Result<i32, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.value(id, row, column, SqlValue::kind);
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn value_int64(&self, id: i64, row: i32, column: i32) -> Result<i64, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.value(id, row, column, |value| match value {
                SqlValue::Integer(v) => *v,
                _ => 0,
            });
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn value_double(&self, id: i64, row: i32, column: i32) -> Result<f64, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.value(id, row, column, |value| match value {
                SqlValue::Float(v) => *v,
                _ => 0.0,
            });
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn value_text(&self, id: i64, row: i32, column: i32) -> Result<String, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.value(id, row, column, |value| match value {
                SqlValue::Text(v) => v.clone(),
                _ => String::new(),
            });
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }

        #[pascal_function]
        pub fn value_blob(&self, id: i64, row: i32, column: i32) -> Result<Vec<u8>, PasError> {
            #[cfg(feature = "sqlite")]
            return self.inner.value(id, row, column, |value| match value {
                SqlValue::Blob(v) => v.clone(),
                _ => Vec::new(),
            });
            #[cfg(not(feature = "sqlite"))]
            unavailable()
        }
    }
}
