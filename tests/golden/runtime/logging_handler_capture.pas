program LoggingHandlerCapture;

// TLogCapture keeps the records it is given (to look at in a test), TLogFanout gives each record
// to the handlers whose Enabled lets it through, and TLog.Handler with no handler set keeps the
// output of the settings beside a capture. A record has the time of the program's clock
// (docs/spec/stdlib/Puy.Logging/README.md 6.1, 6.2).

uses
  System.SysUtils, Puy.Testing, Puy.Logging;

type
  // Lets through Warn and above.
  TWarnOnly = class(TInterfacedObject, ILogHandler)
  public
    Seen: Integer;
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function TWarnOnly.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := Level >= TLogLevel.llWarn;
end;

procedure TWarnOnly.Handle(const Rec: TLogRecord);
begin
  Inc(Seen);
end;

procedure Show(const Cap: TLogCapture);
begin
  WriteLn('captured ', Cap.Count);
  for var R in Cap.Records do
  begin
    Write('  ', Ord(R.Level), ' [', R.Logger, '] ', R.Message);
    for var F in R.Fields do
      Write(' ', F.Key, '=', F.Value.ToString);
    WriteLn;
  end;
end;

begin
  TTestClock.Freeze(TInstant.Parse('2026-12-04T05:06:07.000000008Z'));
  var Cap := TLogCapture.Create;
  TLog.SetHandler(Cap);
  Log.Info('one', ['n', 1]);
  Log.Logger('db').Warn('two', ['sql', 'select 1']);
  Show(Cap);
  WriteLn('time: ', Cap.Records[0].Time.ToString);
  Cap.Clear;
  WriteLn('after Clear ', Cap.Count, ' ', Length(Cap.Records));

  // The output of the settings and a capture
  var Both := TLogCapture.Create;
  var Warn := TWarnOnly.Create;
  TLog.SetHandler(nil);
  TLog.SetHandler(TLogFanout.Create([TLog.Handler, Both, Warn]));
  Log.Info('to both');
  Log.Error('to all three');
  Show(Both);
  WriteLn('warn only saw ', Warn.Seen);

  // A fanout none of whose handlers lets a record through
  TLog.SetHandler(TLogFanout.Create([TWarnOnly.Create]));
  Log.Info('nowhere');
  TLog.SetHandler(TLogFanout.Create([]));
  Log.Error('nowhere either');
  WriteLn('done');
end.
