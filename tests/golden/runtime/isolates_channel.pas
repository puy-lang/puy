program IsolatesChannel;

// TChannel<T> between isolates (docs/spec/isolates.md 14.1): a channel an anonymous method of
// TIsolate.Run captures moves out of the heap with the values in its buffer, and each value sent
// is copied to the isolate that receives it. The rules are those of a channel within an isolate:
// the capacity, an unbuffered channel handing each value over, Close and its closed mark,
// TrySend and TryReceive, for..in, TTask.Select mixing channels of the isolate and channels
// outside it. A channel sent through a channel, or returned by an isolate, refers to the same
// body; a task of the isolate waiting on a channel when it moves out goes on through the body.
// A value that does not fit the receiving isolate is not lost, and a wait on a channel no other
// isolate holds any more ends in EDeadlockError. The deadlines are in tests/cli
// (isolates_channel_deadline), which run on the real clock.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  TPoint = record
    X, Y: Integer;
    Name: string;
  end;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

procedure BufferedValuesMoveOut;
var
  Ch: TChannel<string>;
  Back: TChannel<Integer>;
  W: ITask;
  I: Integer;
begin
  // The values sent before the isolate starts are read there first, in order
  Ch := TChannel<string>.Create(4);
  Back := TChannel<Integer>.Create(16);
  Ch.Send('before');
  Ch.Send('あいう');
  W := TIsolate.Run(
    procedure
    var
      S: string;
    begin
      for S in Ch do
        Back.Send(Length(S));
      Back.Close;
    end);
  for I := 1 to 3 do
    Ch.Send(StringOfChar('x', I * 10));
  Ch.Close;
  for I in Back do
    WriteLn('length ', I);
  W.Wait;
  WriteLn('capacity ', Ch.Capacity, ', closed ', Ch.Closed);
end;

procedure UnbufferedPingPong;
var
  Ping, Pong: TChannel<Integer>;
  W: ITask;
  I: Integer;
begin
  // Each Send waits until the other isolate took the value
  Ping := TChannel<Integer>.Create;
  Pong := TChannel<Integer>.Create;
  W := TIsolate.Run(
    procedure
    var
      N: Integer;
    begin
      for N in Ping do
        Pong.Send(N * 2);
      Pong.Close;
    end);
  for I := 1 to 3 do
  begin
    Ping.Send(I);
    WriteLn('pong ', Pong.Receive);
  end;
  Ping.Close;
  W.Wait;
  WriteLn('pong closed ', not Pong.TryReceive(I), ' ', Pong.Closed);
end;

procedure ClosedChannelMoves;
var
  Ch: TChannel<Integer>;
  F: IFuture<string>;
begin
  // The closed mark moves too: the values left are read, then the channel ends
  Ch := TChannel<Integer>.Create(3);
  Ch.Send(1);
  Ch.Send(2);
  Ch.Close;
  F := TIsolate.Run<string>(
    function: string
    var
      N: Integer;
    begin
      Result := '';
      for N in Ch do
        Result := Result + IntToStr(N) + ' ';
      try
        Ch.Send(3);
      except
        on E: EChannelClosed do
          Result := Result + E.ClassName;
      end;
    end);
  WriteLn('closed channel: ', F.Value);
  try
    Ch.Receive;
  except
    on E: EChannelClosed do Show(E);
  end;
end;

procedure TryOperations;
var
  Ch: TChannel<Integer>;
  W: ITask;
  N: Integer;
begin
  Ch := TChannel<Integer>.Create(1);
  W := TIsolate.Run(
    procedure
    begin
      Ch.Send(5);
    end);
  W.Wait;
  // The buffer holds the value the other isolate sent
  WriteLn('try send full: ', Ch.TrySend(6));
  WriteLn('try receive: ', Ch.TryReceive(N), ' ', N);
  WriteLn('try receive empty: ', Ch.TryReceive(N), ' ', N);
  WriteLn('try send: ', Ch.TrySend(7), ' then ', Ch.Receive);
  Ch.Close;
  try
    Ch.TrySend(8);
  except
    on E: EChannelClosed do Show(E);
  end;
end;

procedure RecordsAndExceptions;
var
  Points: TChannel<TPoint>;
  Errors: TChannel<Exception>;
  P: TPoint;
  F: IFuture<string>;
  E: Exception;
begin
  // Records with managed fields in the buffer when the channel moves out
  Points := TChannel<TPoint>.Create(4);
  P := Default(TPoint);
  P.X := 1;
  P.Y := 2;
  P.Name := 'first';
  Points.Send(P);
  P.X := 3;
  P.Name := 'second';
  Points.Send(P);
  Errors := TChannel<Exception>.Create(1);
  F := TIsolate.Run<string>(
    function: string
    var
      Q: TPoint;
    begin
      Result := '';
      for Q in Points do
        Result := Result + Format('(%d, %d, %s) ', [Q.X, Q.Y, Q.Name]);
      Errors.Send(EArgumentException.Create('sent as a value'));
    end);
  Points.Close;
  E := Errors.Receive;
  WriteLn('exception ', E.ClassName, ': ', E.Message);
  WriteLn('points ', F.Value);
end;

procedure ChannelThroughChannel;
var
  Requests: TChannel<TChannel<string>>;
  Reply: TChannel<string>;
  W: ITask;
begin
  // A channel sent through a channel refers to the same body as the one sent
  Requests := TChannel<TChannel<string>>.Create;
  W := TIsolate.Run(
    procedure
    var
      R: TChannel<string>;
    begin
      for R in Requests do
        R.Send('reply from isolate ' + IntToStr(TIsolate.Number));
    end);
  Reply := TChannel<string>.Create(1);
  Requests.Send(Reply);
  WriteLn(Reply.Receive);
  Requests.Close;
  W.Wait;
end;

procedure ChannelAsResult;
var
  F: IFuture<TChannel<Integer>>;
  Ch: TChannel<Integer>;
begin
  // A channel an isolate returns moves out of its heap with its buffer when the isolate ends
  F := TIsolate.Run<TChannel<Integer>>(
    function: TChannel<Integer>
    begin
      Result := TChannel<Integer>.Create(2);
      Result.Send(7);
      Result.Send(8);
    end);
  Ch := F.Value;
  WriteLn('from the result: ', Ch.Receive, ' ', Ch.Receive, ', capacity ', Ch.Capacity);
end;

procedure WaitingTaskGoesOn;
var
  Ch: TChannel<Integer>;
  Waiter: IFuture<Integer>;
  W: ITask;
begin
  // A task waiting on the channel when it moves out receives through the body
  Ch := TChannel<Integer>.Create;
  Waiter := TTask.Future<Integer>(
    function: Integer
    begin
      Result := Ch.Receive;
    end);
  TTask.Yield;
  W := TIsolate.Run(
    procedure
    begin
      Ch.Send(42);
    end);
  WriteLn('the waiting task got ', Waiter.Value);
  W.Wait;
end;

procedure SelectMixes;
var
  Local, Outer: TChannel<Integer>;
  Go: TChannel<Boolean>;
  W: ITask;
  R: ISelectCase<Integer>;
  K: Integer;
begin
  // TTask.Select over a channel of the isolate and a channel outside it
  Local := TChannel<Integer>.Create;
  Outer := TChannel<Integer>.Create;
  Go := TChannel<Boolean>.Create;
  W := TIsolate.Run(
    procedure
    begin
      Go.Receive;
      Outer.Send(10);
      Go.Receive;
      Outer.Send(20);
    end);
  R := Outer.Receiving;
  Go.Send(True);
  K := TTask.Select([Local.Receiving, R]);
  WriteLn('select chose ', K, ': ', R.Value);
  WriteLn('try select: ', TTask.TrySelect([Local.Receiving, R]));
  // A sending case of the isolate's channel is taken while the outer one has nothing
  TTask.Future(
    procedure
    begin
      WriteLn('local received ', Local.Receive);
    end);
  K := TTask.Select([R, Local.Sending(5)]);
  WriteLn('select chose ', K);
  TTask.Yield;
  Go.Send(True);
  K := TTask.Select([Local.Receiving, R]);
  WriteLn('select chose ', K, ': ', R.Value);
  W.Wait;
  Outer.Close;
  K := TTask.Select([Local.Receiving, R]);
  try
    R.Value;
  except
    on E: EChannelClosed do
      WriteLn('select chose ', K, ' closed');
  end;
end;

procedure ReceiveOutOfMemory;
var
  Ch: TChannel<string>;
  F: IFuture<string>;
  O: TIsolateOptions;
begin
  // A value that does not fit the heap of the isolate receiving it goes back to the front of the
  // channel: the next Receive gets it
  Ch := TChannel<string>.Create(1);
  O := Default(TIsolateOptions);
  O.MemoryLimit := 4000000;
  F := TIsolate.Run<string>(
    function: string
    var
      Big: string;
    begin
      Big := StringOfChar('b', 2500000);
      try
        Result := IntToStr(Length(Ch.Receive) + Length(Big));
      except
        on E: EOutOfMemory do
        begin
          Big := '';
          Result := E.ClassName + ', then ' + IntToStr(Length(Ch.Receive) + Length(Big));
        end;
      end;
    end, O);
  Ch.Send(StringOfChar('a', 2000000));
  WriteLn(F.Value);
end;

procedure OtherIsolateLetGo;
var
  Ch: TChannel<Integer>;
  W: ITask;
begin
  // While another isolate holds the channel, the wait is outside the isolate; once it ended and
  // let go of the channel, nothing can wake the wait any more
  Ch := TChannel<Integer>.Create;
  W := TIsolate.Run(
    procedure
    begin
      Ch.Send(Ch.Receive + 1);
    end);
  Ch.Send(1);
  WriteLn('back ', Ch.Receive);
  W.Wait;
  try
    Ch.Receive;
  except
    on E: EDeadlockError do Show(E);
  end;
end;

begin
  BufferedValuesMoveOut;
  UnbufferedPingPong;
  ClosedChannelMoves;
  TryOperations;
  RecordsAndExceptions;
  ChannelThroughChannel;
  ChannelAsResult;
  WaitingTaskGoesOn;
  SelectMixes;
  ReceiveOutOfMemory;
  OtherIsolateLetGo;
end.
