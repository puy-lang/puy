program LoggingScope;

// The fields a record gets besides those of the call (docs/spec/stdlib/Puy.Logging/README.md 4.2,
// 4.3): those of Bind (the latest first, kept by the loggers made under it), then those of the
// scopes of TLog.WithFields from the inner one. The scope ends with its procedure, also when it
// raises; a task starts with the scope of the task that starts it (a later change does not reach
// it, and it keeps the scope after the scope ends), and a new isolate starts without one.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Logging;

function Entry: Integer;
begin
  Log.Info('in the isolate', ['n', 1]);
  Result := 0;
end;

begin
  var Svc := Log.Bind(['svc', 'api']).Bind(['ver', 2]);
  Svc.Info('bound', ['call', 1]);
  Svc.Logger('db').Info('child logger');
  Log.Info('default logger is not bound');

  var Late: IFuture<Integer> := nil;
  TLog.WithFields(['request_id', 'r-1'],
    procedure
    begin
      Svc.Info('in the scope', ['call', 1]);
      TIsolate.Run<Integer>(Entry).Value;
      var F := TTask.Future<Integer>(
        function: Integer
        begin
          TTask.Yield;
          Log.Info('in a task');
          Result := 0;
        end);
      Late := TTask.Detached<Integer>(
        function: Integer
        begin
          TTask.Yield;
          TTask.Yield;
          TTask.Yield;
          Log.Info('in a task after the scope');
          Result := 0;
        end);
      TLog.WithFields(['user', 'alice', LogGroup('http', ['method', 'GET'])],
        procedure
        begin
          Log.Info('nested');
          F.Value;
        end);
      try
        TLog.WithFields(['step', 3],
          procedure
          begin
            raise Exception.Create('stop');
          end);
      except
        on E: Exception do
          Log.Info('after the exception');
      end;
    end);
  Log.Info('outside');
  Late.Value;
end.
