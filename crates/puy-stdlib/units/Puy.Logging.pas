unit Puy.Logging;

// Structured logging: records with a level, a logger name, a message and typed key-value
// fields, written as text or JSON Lines by the settings of the log (PUY_LOG_*), with the fields
// of the loggers (Bind) and of the scopes of the tasks (TLog.WithFields), or given to the
// handler of the isolate (TLog.SetHandler).
// See docs/spec/stdlib/Puy.Logging/README.md.

interface

uses
  System.SysUtils;

{$I Puy.Logging/TLogField.Interface.inc}
{$I Puy.Logging/TLogHandler.Interface.inc}
{$I Puy.Logging/TLogger.Interface.inc}

implementation

uses
  Puy.Serialization;

{$I Puy.Logging/TLogField.Implementation.inc}
{$I Puy.Logging/TLogHandler.Implementation.inc}
{$I Puy.Logging/TLogger.Implementation.inc}

end.
