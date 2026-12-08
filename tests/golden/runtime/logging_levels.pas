// puy-test: log-level=warn;server=debug;server.db=trace
program LoggingLevels;

// The threshold of a logger is the level of the longest prefix of its name, at a `.`, that the
// settings of the log give one (here `warn`, `server=debug`, `server.db=trace`;
// docs/spec/stdlib/Puy.Logging/README.md 4.1). IsEnabled tells it; the records below it are not
// written.

uses
  Puy.Logging;

procedure Show(const L: TLogger);
begin
  WriteLn('[', L.Name, '] trace=', L.IsEnabled(TLogLevel.llTrace), ' debug=',
    L.IsEnabled(TLogLevel.llDebug), ' info=', L.IsEnabled(TLogLevel.llInfo), ' warn=',
    L.IsEnabled(TLogLevel.llWarn));
end;

procedure Each(const L: TLogger);
begin
  L.Trace('trace');
  L.Debug('debug');
  L.Info('info');
  L.Warn('warn');
  L.Error('error');
end;

begin
  var Server := TLog.Logger('server');
  var Db := Server.Logger('db');
  var Other := TLog.Logger('serverx');
  var All: TArray<TLogger> := [Log, Server, Db, Other, Db.Logger('pool')];
  for var L in All do
  begin
    Show(L);
    Each(L);
  end;
end.
