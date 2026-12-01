type
  // The errors of Puy.Data and of the drivers (docs/spec/stdlib/Puy.Data/README.md 7). A driver
  // raises the child that fits, or EDbError, or a child of its own.
  EDbError = class(Exception);
  // A query that had to give a row gave none.
  EDbNoRows = class(EDbError);
  // A constraint (unique, foreign key, not null, check) refused a change.
  EDbConstraintError = class(EDbError);
  // The database stayed locked for longer than the driver waits.
  EDbBusyError = class(EDbError);
  // The connection to the database failed or was lost.
  EDbConnectionError = class(EDbError);
