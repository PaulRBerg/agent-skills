# Effect SQL

Core SQL modules ship inside `effect` under `effect/sql` (`SqlClient`, `SqlSchema`, `SqlResolver`, `SqlError`,
`Statement`, `Migrator`). They are `@stability unstable`. Drivers live in `@effect/sql-*` packages (`@effect/sql-pg`,
`@effect/sql-sqlite-node`, ...) at the same version as `effect`. Variant models moved to `effect/schema/Model`. Use the
installed declarations for exact driver and helper signatures. Keep SQL at repository boundaries and return domain
values rather than unchecked row shapes. From 4.1.0, import `fromFileSystem` from `effect/sql/MigratorFileSystem`. The
`effect/sql` barrel no longer exports it. Driver migrators other than `@effect/sql-sqlite-react-native` still re-export
it.

From 4.1.3, a driver client such as `PgClient` is not a subtype of `SqlClient.SqlClient`. If code that picks between
driver layers does not typecheck, annotate the result as `Layer.Layer<SqlClient.SqlClient, E>`.

```ts
import { SqlClient, SqlSchema } from "effect/sql";
import { PgClient } from "@effect/sql-pg";
```

## Decode Rows

Build queries with `SqlSchema.*({ Request, Result, execute })` and pick the constructor whose cardinality matches:

- `findAll` returns an array. `findNonEmpty` fails with `Cause.NoSuchElementError` on zero rows.
- `findOne` returns the first row or fails with `Cause.NoSuchElementError` (v3 `single`).
- `findOneOption` returns `Option<A>` (v3 `findOne`).
- `SqlSchema.void` encodes the request and discards the result.

A raw SQL type parameter describes a row but does not validate database output. Use precise schemas for identifiers,
literals, decimals, and encoded values. When no row is normal, use `findOneOption`. When the service contract requires
existence, translate absence to a tagged domain error.

## Preserve Repository and Transaction Boundaries

`SqlError` carries a tagged `reason` (`UniqueViolation`, `ConstraintError`, `DeadlockError`, `SerializationError`,
`ConnectionError`, ...) and an `isRetryable` getter. Branch on the reason with `Effect.catchReason("SqlError", ...)`
instead of parsing driver messages. Repository services may expose domain errors while retaining driver and decode
causes for diagnostics. Map expected SQL or decode failures with `Effect.mapError`. Do not map defects through
`Effect.catchCause` in ordinary repository code.

Use `sql.withTransaction` for writes that must commit atomically. Include audit, outbox, or ledger writes in the same
transaction only when the product invariant requires one commit boundary.

From 4.2.0, `SqlClient.batch` returns result sets as a typed tuple. PostgreSQL and libSQL run a batch atomically in one
round trip. On drivers without `Connection.executeBatch`, `batch` runs each statement separately. Use `withTransaction`
when those statements must commit together.

To retry deadlocks or serialization failures, wrap the outermost `withTransaction` in `Effect.retry`. Match
`DeadlockError` and `SerializationError` explicitly. Do not retry on `isRetryable` alone, because it includes
`ConnectionError`. A `COMMIT` that lost its connection may have committed. A retry would then apply its writes twice.

From 4.0.6, use `sql.afterCommit(effect)` to signal committed changes, such as waking workers or invalidating caches. It
runs after the outermost commit, or immediately outside a transaction. A rollback or a failed `COMMIT` discards it. If
the process exits before it runs, the effect is lost. Write required follow-up work to a table in the same transaction.

From 4.1.3, statements from a fiber that outlives the transaction it was forked in fail with `SqlError`. For work after
the commit, use `afterCommit`. For work outside the transaction, fork with `Context.omit(sql.transactionService)`.

If SQLite rolls back the transaction, let the error escape `withTransaction`. Later statements can otherwise autocommit
on drivers that do not detect the rollback. From 4.2.1, drivers with the `isTransaction` hook reject later statements
and nested transactions in that scope when the database reports that the transaction has ended.
