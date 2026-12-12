unit Puy.Data;

// The common interface of databases (docs/spec/stdlib/Puy.Data/README.md): TDatabase, a pool of
// connections that lends one for each Exec / Query, the connection fixed with
// TDatabase.Connection, the transactions, the rows of a query, the values a database stores,
// and the abstract classes a driver implements. Written in Pascal only; a driver (such as
// Puy.Data.Sqlite) inherits the classes of Puy.Data/Driver.Interface.inc.
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.

interface

uses
  Puy.Serialization,
  Puy.Tasks,
  System.SysUtils,
  System.TimeSpan;

{$I Puy.Data/Errors.Interface.inc}
{$I Puy.Data/TDbValue.Interface.inc}
{$I Puy.Data/Driver.Interface.inc}
{$I Puy.Data/TDbArgs.Interface.inc}
{$I Puy.Data/TDatabase.Interface.inc}

implementation

uses
  System.Diagnostics,
  System.Math,
  System.Rtti;

{$I Puy.Data/Errors.Implementation.inc}
{$I Puy.Data/TDbValue.Implementation.inc}
{$I Puy.Data/Driver.Implementation.inc}
{$I Puy.Data/TDbArgs.Implementation.inc}
{$I Puy.Data/TDatabase.Implementation.inc}

end.
