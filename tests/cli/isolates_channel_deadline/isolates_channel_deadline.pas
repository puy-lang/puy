program IsolatesChannelDeadline;

// A wait on a channel another isolate holds is a wait outside the isolate (docs/spec/isolates.md
// 14.1): a deadline ends it on the real clock, its entry leaves the body (the value sent next goes
// to the other isolate, not to the wait given up), and a cancellation ends a send the same way.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

procedure Main;
var
  Ch: TChannel<Integer>;
  W: ITask;
  G: ITask;
begin
  Ch := TChannel<Integer>.Create;
  W := TIsolate.Run(
    procedure
    begin
      Ch.Send(Ch.Receive + 1);
    end);
  try
    TTask.WithTimeout(50,
      procedure
      begin
        Ch.Receive;
      end);
  except
    on E: ETimeoutError do Show(E);
  end;
  Ch.Send(1);
  WriteLn('after the deadline ', Ch.Receive);
  W.Wait;

  // A send waiting in the body is canceled; the value is not sent
  W := TIsolate.Run(
    procedure
    begin
      Sleep(200);
      Ch.Send(Ch.Receive * 10);
    end);
  G := TTask.Future(
    procedure
    begin
      Ch.Send(5);
    end);
  Sleep(50);
  G.Cancel;
  try
    G.Wait;
  except
    on E: ECanceledError do Show(E);
  end;
  Ch.Send(7);
  WriteLn('after the cancellation ', Ch.Receive);
  W.Wait;
end;

begin
  Main;
end.
