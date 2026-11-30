program IsolatesCancel;

// TIsolate.Run takes over the caller's scope (docs/spec/isolates.md 12.6): its deadline, the
// cancellation of a task group and Cancel send the isolate a cancellation, which it receives as
// ECanceledError where it waits; the future then fails with it (Canceled). TIsolate.Detached
// does not take over the scope, but Cancel reaches it. A caller that gives up waiting for the
// future with Value (its deadline) sends the isolate a cancellation too; a caller that gives up
// WaitForAll does not. An isolate that catches the cancellation ends as it returns.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

// Waits for a cancellation, and tells how it came by the value it returns.
function Waiting: TIsolateFunc<string>;
begin
  Result :=
    function: string
    begin
      try
        Sleep(60000);
        Result := 'not canceled';
      except
        on E: ECanceledError do
          Result := 'canceled: ' + E.Message;
      end;
    end;
end;

procedure Show(const Name: string; const F: IFuture<string>);
begin
  try
    WriteLn(Name, ': ', F.Value, ' (status ', Ord(F.Status), ')');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message, ' (status ', Ord(F.Status), ')');
  end;
end;

var
  Run, Detached, Canceled, Given, All: IFuture<string>;
  Raised: ITask;
begin
  try
    TTask.WithTimeout(100,
      procedure
      begin
        Run := TIsolate.Run<string>(Waiting());
        Detached := TIsolate.Detached<string>(
          function: string
          begin
            Sleep(300);
            Result := 'not canceled';
          end);
        Sleep(60000);
      end);
  except
    on E: ETimeoutError do
      WriteLn('main: ', E.ClassName);
  end;
  Show('Run under a deadline', Run);
  Show('Detached under a deadline', Detached);

  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      Run := TIsolate.Run<string>(Waiting());
      G.Cancel;
    end);
  Show('Run in a canceled group', Run);

  Canceled := TIsolate.Detached<string>(Waiting());
  Sleep(50);
  Canceled.Cancel;
  Show('Detached, Cancel', Canceled);

  Raised := TIsolate.Run(
    procedure
    begin
      Sleep(60000);
    end);
  Raised.Cancel;
  try
    Raised.Wait;
  except
    on E: Exception do
      WriteLn('Run, Cancel: ', E.ClassName, ' (status ', Ord(Raised.Status), ')');
  end;

  Given := TIsolate.Run<string>(Waiting());
  try
    TTask.WithTimeout(100,
      procedure
      begin
        WriteLn(Given.Value);
      end);
  except
    on E: ETimeoutError do
      WriteLn('main: ', E.ClassName);
  end;
  Show('a wait given up', Given);

  All := TIsolate.Run<string>(
    function: string
    begin
      Sleep(300);
      Result := 'not canceled';
    end);
  try
    TTask.WithTimeout(100,
      procedure
      begin
        TTask.WaitForAll([All]);
      end);
  except
    on E: ETimeoutError do
      WriteLn('main: ', E.ClassName);
  end;
  Show('WaitForAll given up', All);
end.
