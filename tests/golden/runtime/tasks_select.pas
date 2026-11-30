// puy-test: clock=0
program TasksSelect;

// TTask.Select, TrySelect and After (docs/spec/tasks.md 7.3): the index of the case chosen, its
// operation done; a task and a time are cases too; the cases ready at once are chosen at random
// with the isolate's generator (the same each run under a fixed seed); the errors.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  var Left: Integer;
  var A := TChannel<string>.Create;
  var B := TChannel<Integer>.Create(1);
  var RA := A.Receiving;
  var RB := B.Receiving;

  // Nothing is ready: TrySelect gives -1, Select waits for the first case to be
  var Never := TTask.After(1000);
  WriteLn(TTask.TrySelect([RA, RB, Never]));
  TTask.Future(procedure begin Sleep(10); A.Send('hello') end);
  case TTask.Select([RA, RB, Never]) of
    0: WriteLn('A: ', RA.Value);
    1: WriteLn('B: ', RB.Value);
    2: WriteLn('time');
  end;
  try
    RB.Value;
  except
    on E: EInvalidOperation do Show(E);
  end;

  // A send case, and the time case when nothing else comes
  var Out := TChannel<Integer>.Create;
  var Got := TTask.Future<Integer>(function: Integer begin Result := Out.Receive end);
  WriteLn(TTask.Select([Out.Sending(42), TTask.After(100)]), ' got ', Got.Value);
  WriteLn(TTask.Select([Out.Sending(43), TTask.After(100)]));

  // A task case: ready once the task has finished
  var Slow := TTask.Future<Integer>(function: Integer begin Sleep(30); Result := 5 end);
  var Work: ITask := Slow;
  WriteLn(TTask.Select([RA, Work, TTask.After(100)]), ' value ', Slow.Value);

  // Several ready at once: each is chosen now and then
  var Counts: array[0..2] of Integer := (0, 0, 0);
  var C0 := TChannel<Integer>.Create(1);
  var C1 := TChannel<Integer>.Create(1);
  var C2 := TChannel<Integer>.Create(1);
  for var I := 1 to 300 do
  begin
    C0.TrySend(0);
    C1.TrySend(1);
    C2.TrySend(2);
    var K := TTask.Select([C0.Receiving, C1.Receiving, C2.Receiving]);
    Inc(Counts[K]);
  end;
  WriteLn('each chosen: ', (Counts[0] > 50) and (Counts[1] > 50) and (Counts[2] > 50),
    ', total ', Counts[0] + Counts[1] + Counts[2]);

  // The same case twice in one select, and one case used by two tasks at once: each wait keeps
  // its own place in the queue, so no value is lost or mixed up
  var Same := TChannel<Integer>.Create;
  var RS := Same.Receiving;
  TTask.Future(procedure begin Same.Send(42) end);
  WriteLn(TTask.Select([RS, RS]), ' ', RS.Value);
  var TA := TTask.Future(procedure begin TTask.Select([RS]); WriteLn('first got ', RS.Value) end);
  var TB := TTask.Future(procedure begin TTask.Select([RS]); WriteLn('second got ', RS.Value) end);
  TTask.Yield;
  Same.Send(1);
  Same.Send(2);
  TTask.WaitForAll([TA, TB]);
  var SS := Same.Sending(5);
  var Taker := TTask.Future<Integer>(function: Integer begin Sleep(10); Result := Same.Receive end);
  WriteLn(TTask.Select([SS, SS]), ' taken ', Taker.Value, ', left ', Same.TryReceive(Left), ' ', Left);

  // A closed channel: its receive case is ready, and Value raises; its send case raises
  A.Close;
  WriteLn(TTask.Select([RA, TTask.After(100)]));
  try
    RA.Value;
  except
    on E: EChannelClosed do Show(E);
  end;
  try
    TTask.Select([A.Sending('x')]);
  except
    on E: EChannelClosed do Show(E);
  end;

  // A deadline ends the whole wait
  var Quiet := TChannel<Integer>.Create;
  try
    TTask.WithTimeout(20,
      procedure
      begin
        TTask.Select([Quiet.Receiving, TTask.After(1000)]);
      end);
  except
    on E: ETimeoutError do Show(E);
  end;

  try
    TTask.Select([]);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TTask.TrySelect([RB, nil]);
  except
    on E: EArgumentNilException do Show(E);
  end;
  // Only channels left to wait on, and nobody sends
  try
    TTask.Select([Quiet.Receiving]);
  except
    on E: EDeadlockError do Show(E);
  end;
end.
