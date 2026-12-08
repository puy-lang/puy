// puy-test: log-time=utc
program LoggingHandlerTime;

// A handler writes the time of the record, not the time it is written at
// (docs/spec/stdlib/Puy.Logging/README.md 6.1, 6.2): records kept by TLogCapture and given later
// to TLogTextHandler and TLogJsonHandler keep their time, while a record written now has the
// time now. The times come from the stopped virtual clock.

uses
  System.SysUtils, Puy.Testing, Puy.Logging;

begin
  TTestClock.Freeze(TInstant.Parse('2026-12-04T05:06:07.250Z'));
  var Cap := TLogCapture.Create;
  TLog.SetHandler(Cap);
  Log.Info('kept', ['n', 1]);
  Log.Logger('db').Warn('kept too');
  TLog.SetHandler(nil);
  TTestClock.Advance(1500);
  Log.Info('written now');
  var Text := TLogTextHandler.Create;
  var Json := TLogJsonHandler.Create;
  for var R in Cap.Records do
  begin
    Text.Handle(R);
    Json.Handle(R);
  end;
end.
