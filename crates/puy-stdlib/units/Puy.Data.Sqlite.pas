unit Puy.Data.Sqlite;

// The SQLite driver of Puy.Data (docs/spec/stdlib/Puy.Data.Sqlite/README.md): TSqliteDriver
// opens a connection on a thread of its own (Puy.Data.Sqlite.Native) and implements the
// abstract classes of Puy.Data over it.

interface

uses
  Puy.Data,
  System.SysUtils,
  System.TimeSpan;

{$I Puy.Data.Sqlite/Errors.Interface.inc}
{$I Puy.Data.Sqlite/TSqliteDriver.Interface.inc}

implementation

uses
  Puy.Data.Sqlite.Native,
  Puy.Tasks;

{$I Puy.Data.Sqlite/Errors.Implementation.inc}
{$I Puy.Data.Sqlite/TSqliteDriver.Implementation.inc}

end.
