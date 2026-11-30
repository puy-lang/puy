// puy-test: clock=0
program TasksChannel;

// TChannel<T> within an isolate (docs/spec/tasks.md 7.1): an unbuffered channel hands each value
// over, a buffered one keeps up to its capacity, Close wakes the waiting tasks, and for..in ends
// when the channel is closed and empty. Also the errors and the waits under deadlines.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  // Unbuffered: the sender waits until a receiver takes each value
  var Ch := TChannel<Integer>.Create;
  WriteLn('capacity ', Ch.Capacity, ', closed ', Ch.Closed);
  var P := TTask.Future(
    procedure
    begin
      for var I := 1 to 3 do
      begin
        WriteLn('send ', I);
        Ch.Send(I);
      end;
      Ch.Close;
      WriteLn('closed');
    end);
  for var X in Ch do
    WriteLn('received ', X);
  P.Wait;
  WriteLn('closed ', Ch.Closed);
  Ch.Close;
  WriteLn('second close does nothing');
  try
    Ch.Send(4);
  except
    on E: EChannelClosed do Show(E);
  end;
  try
    Ch.Receive;
  except
    on E: EChannelClosed do Show(E);
  end;

  // Buffered: TrySend fails when full, the values left are read after Close
  var B := TChannel<string>.Create(2);
  WriteLn(B.TrySend('a'), ' ', B.TrySend('b'), ' ', B.TrySend('c'));
  var S: string;
  WriteLn(B.TryReceive(S), ' ', S);
  B.Send('d');
  B.Close;
  WriteLn(B.Receive, ' ', B.Receive);
  WriteLn(B.TryReceive(S));
  try
    B.TrySend('e');
  except
    on E: EChannelClosed do Show(E);
  end;

  // A sender waiting on a full buffer goes on once a value is received
  var F := TChannel<Integer>.Create(1);
  F.Send(1);
  var Q := TTask.Future(
    procedure
    begin
      F.Send(2);
      WriteLn('second value sent');
    end);
  TTask.Yield;
  WriteLn('got ', F.Receive);
  Q.Wait;
  WriteLn('got ', F.Receive);

  // Close wakes the tasks waiting: receivers and senders get EChannelClosed
  var C := TChannel<Integer>.Create;
  var R1 := TTask.Future<Integer>(function: Integer begin Result := C.Receive end);
  var S1 := TTask.Future(procedure begin C.Send(9) end);
  TTask.Yield;
  WriteLn('receive got ', R1.Value);
  var R2 := TTask.Future<Integer>(function: Integer begin Result := C.Receive end);
  TTask.Yield;
  C.Close;
  try
    R2.Wait;
  except
    on E: EChannelClosed do Show(E);
  end;
  S1.Wait;

  // A wait for a value meets the deadline of its scope
  var Idle := TChannel<Integer>.Create;
  try
    TTask.WithTimeout(50, procedure begin Idle.Receive end);
  except
    on E: ETimeoutError do Show(E);
  end;

  // A value handed over before the receiver goes on is kept: the cancellation is raised at the
  // next wait instead
  var Last := TTask.Future<Integer>(
    function: Integer
    begin
      Result := Idle.Receive;
      WriteLn('kept ', Result);
      try
        TTask.Yield;
      except
        on E: ECanceledError do WriteLn('canceled at the next wait');
      end;
    end);
  TTask.Yield;
  Idle.Send(7);
  Last.Cancel;
  WriteLn('value ', Last.Value);

  try
    TChannel<Integer>.Create(-1);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;

  // Nobody sends: every task waits
  try
    Idle.Receive;
  except
    on E: EDeadlockError do Show(E);
  end;
end.
