program SignalsSecondInterrupt;

// A program that watches SIGINT and goes on is ended by the second `run.interrupt()`, as an
// unwatched SIGINT ends it: EInterrupted where it waits, `finally`, exit code 130
// (docs/spec/web.md 4.8).

uses System.SysUtils, Puy.Signals;

begin
  var Watcher := TSignals.Watch([TSignal.sigInt]);
  WriteLn('ready');
  try
    Watcher.Receive;
    WriteLn('ignored SIGINT');
    Watcher.Receive;
    WriteLn('ignored SIGINT again');
    try
      Watcher.Receive;
      WriteLn('not reached');
    except
      on E: EInterrupted do
      begin
        WriteLn(E.Message);
        raise;
      end;
    end;
  finally
    WriteLn('cleaned up');
  end;
end.
