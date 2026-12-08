program LoggingHandler;

// A handler of the isolate (docs/spec/stdlib/Puy.Logging/README.md 6.3): the records the
// settings let through go to its Enabled, then to Handle, on the task that writes them, with the
// time, level, logger, message, fields (call, Bind, scopes), task and isolate. A record written
// in Handle goes to the writer of the log instead. SetHandler(nil) goes back to the settings,
// TLog.Handler gives the handler of the settings when none is set, and a new isolate starts
// without the handler.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Testing, Puy.Logging;

type
  TShow = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function TShow.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  // Leaves out the logger 'quiet'
  Result := Logger <> 'quiet';
end;

procedure TShow.Handle(const Rec: TLogRecord);
begin
  Write('handled ', Ord(Rec.Level), ' [', Rec.Logger, '] ', Rec.Message, ' task=', Rec.Task,
    ' isolate=', Rec.Isolate, ' time=', Rec.Time.ToString, ' fields:');
  for var F in Rec.Fields do
    if F.IsGroup then
      Write(' ', F.Key, '=<group>')
    else
      Write(' ', F.Key, '=', F.Value.ToString);
  WriteLn;
  // A record of the handler's own goes to the writer of the log
  Log.Info('inside the handler', ['of', Rec.Message]);
end;

function Entry: Integer;
begin
  Log.Info('in the isolate');
  Result := 0;
end;

begin
  TTestClock.Freeze(TInstant.Parse('2026-12-04T01:02:03.456789Z'));
  Log.Info('before the handler');
  TLog.SetHandler(TShow.Create);
  Log.Info('plain');
  Log.Debug('below the threshold');
  Log.Logger('quiet').Warn('left out by Enabled');
  var Svc := Log.Logger('svc').Bind(['ver', 2]);
  TLog.WithFields(['req', 'r-1'],
    procedure
    begin
      Svc.Warn('fields', ['n', 1, LogGroup('g', ['a', 1])]);
      TTask.Future<Integer>(
        function: Integer
        begin
          Log.Error('in a task');
          Result := 0;
        end).Value;
    end);
  TIsolate.Run<Integer>(Entry).Value;
  WriteLn('handler set: ', (TLog.Handler as TObject).ClassName);
  TLog.SetHandler(nil);
  WriteLn('no handler: ', (TLog.Handler as TObject).ClassName);
  Log.Info('after the handler');
  // The handler of the settings, set as the handler, writes as without one
  TLog.SetHandler(TLog.Handler);
  Log.Info('through the handler of the settings', ['k', 'v']);
  TLog.SetHandler(TLogTextHandler.Create);
  Log.Info('text', ['k', 'v w']);
  TLog.SetHandler(TLogJsonHandler.Create);
  Log.Logger('j').Warn('json', ['k', 1]);
end.
