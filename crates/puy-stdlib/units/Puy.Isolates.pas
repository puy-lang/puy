unit Puy.Isolates;

// Isolates and the values passed between them (docs/spec/isolates.md,
// docs/spec/stdlib/Puy.Isolates/README.md). TIsolateProc, TIsolateFunc<T> and TShared<T> are
// known to the compiler by their full names: the conversions to the procedural types and the
// type arguments of TShared<T> and TIsolateFunc<T> are checked (isolates.md chapters 1 and 2).
// TShared<T> holds a frozen value (isolates.md chapter 5): the compiler reads S.Value and the
// fields and elements after it as a path through the frozen value, copying only what the path
// reads out. TChannel<T> works within an isolate (docs/spec/tasks.md 7.1) with the tokens,
// waits and queues of Puy.Tasks until it is copied to another isolate: then it moves out of the
// heap, and its operations copy the values through the body outside (isolates.md 14.1).
// TParallel hands chunks of the items to the isolates of a pool the calling isolate keeps
// (isolates.md chapter 17); they run PoolMain, which takes one chunk after another.

interface

uses
  Puy.Tasks,
  System.SysUtils;

type
  TIsolateProc = reference to procedure;
  TIsolateFunc<T> = reference to function: T;
  // The procedural types of TParallel (isolates.md 17.1): each item is copied to the isolate
  // that handles it, and the result is copied back
  TIsolateProc<T> = reference to procedure(const Item: T);
  TIsolateFunc<T, R> = reference to function(const Item: T): R;

  TShared<T> = record
  private
    // The frozen value; nil while empty (isolates.md 5.2, 7.2)
    FRoot: TFrozenRef;
    function GetValue: T;
    function GetIsEmpty: Boolean;
  public
    class function Create(AValue: T): TShared<T>; static;
    property Value: T read GetValue;
    property IsEmpty: Boolean read GetIsEmpty;
  end;

  // An exception from another isolate whose class cannot be made again there (isolates.md
  // 4.3). The VM looks it up by its fully qualified name and makes it without a constructor.
  // It writes FOriginalClassName as the class's last slot: keep it the last field.
  EIsolateError = class(Exception)
  private
    FOriginalClassName: string;
  public
    property OriginalClassName: string read FOriginalClassName;
  end;

  // An isolate whose initialization failed, or that could not be made (isolates.md 12.3). The
  // VM looks it up by its fully qualified name and writes FFailedUnit as the class's last slot:
  // keep it the last field.
  EIsolateInitError = class(Exception)
  private
    FFailedUnit: string;
  public
    property FailedUnit: string read FFailedUnit;
  end;

  EChannelClosed = class(Exception);

  TChannel<T> = class;
  IReceiver<T> = interface;

  // The sending side of a channel: TChannel<T> within and between isolates, and
  // TRemoteChannel<T> (Puy.IO.Channels) over a connection.
  ISender<T> = interface
    procedure Send(const Value: T);
    procedure Close;
  end;

  // The for-in of an IReceiver<T>: it ends when the channel is closed and empty, instead of
  // EChannelClosed. A TChannel<T> is received from directly; any other receiver through Receive,
  // with EChannelClosed for the end.
  TReceiverEnumerator<T> = record
  private
    FChannel: TChannel<T>;
    FReceiver: IReceiver<T>;
    FCurrent: T;
  public
    class function Create(const Receiver: IReceiver<T>): TReceiverEnumerator<T>; static;
    function MoveNext: Boolean;
    property Current: T read FCurrent;
  end;

  // The receiving side of a channel (see ISender<T>).
  IReceiver<T> = interface
    function Receive: T;
    function TryReceive(out Value: T): Boolean;
    function GetEnumerator: TReceiverEnumerator<T>;
  end;

  // A wait in a queue of a channel, with the value it sends or receives.
  TValueWaiter<T> = class(TWaiter)
  public
    Value: T;
    // A case of a select put in the body of a channel outside the heap, not in its queues
    Outer: Boolean;
  end;

  // What the channels of every type share; not part of the API. The VM reads and writes these
  // fields when the channel moves out of the heap (docs/spec/isolates.md 14.1): keep them
  // first and in this order, with FBuffer the first field of TChannel<T>.
  TChannelCore = class(TRefObject)
  private
    // The body outside the heap, once the channel moved out of it (FMoved)
    FOuter: TFrozenRef;
    FMoved: Boolean;
    FCapacity: Integer;
    FClosed: Boolean;
    // The first value of the buffer, and the number of values in it
    FHead: Integer;
    FCount: Integer;
  end;

  // A channel between the tasks of an isolate (docs/spec/tasks.md 7.1), and between isolates
  // once it moved out of the heap (docs/spec/isolates.md 14.1).
  TChannel<T> = class(TChannelCore, ISender<T>, IReceiver<T>)
  private
    // The values sent and not received yet: a ring of FCapacity places
    FBuffer: TArray<T>;
    // The waits of the tasks waiting to receive and to send (TValueWaiter<T>)
    FReceivers: TWaiterQueue;
    FSenders: TWaiterQueue;
    procedure Push(const Value: T);
    function Pop: T;
    // Receives without waiting: from the buffer or a sender waiting (False: neither).
    function TakeValue(out Value: T): Boolean;
    // Sends without waiting: to a receiver waiting or into the buffer (False: neither).
    function PutValue(const Value: T): Boolean;
    // Waits in the queue of the senders (Send) or of the receivers with the value V (to send);
    // the waiter, which has the value received, or nil when woken with nothing passed (by the
    // channel moving out of the heap; isolates.md 14.1). A Send raises EChannelClosed when the
    // channel closed. Nothing is lent while it waits: the queues are
    // fields the other tasks change (docs/spec/tasks.md 2.3).
    function WaitIn(Send: Boolean; const V: T): TValueWaiter<T>;
    // Sends within the isolate, waiting if needed (False: the channel is outside the heap, or
    // moved out while waiting, and the value is not sent)
    function SendWithin(const Value: T): Boolean;
    // Send taking Value over: the variable may be left empty. The compiler calls it for a Send of
    // a temporary value (docs/spec/isolates.md 3.2)
    procedure SendOwned(var Value: T);
    // An array of the one value in the variable, which is left empty
    class function Hold(var Value: T): TArray<T>; static;
    // SendWithin of the one value in Held
    function SendHeld(const Held: TArray<T>): Boolean;
    // Receive, or False when the channel is closed and empty.
    function ReceiveOrEnd(out Value: T): Boolean;
    function GetCapacity: Integer;
    function GetClosed: Boolean;
    // The operations through the body outside the heap
    // Sends the one value in Held, moving what nothing else refers to; Held has it back when it
    // is not sent (False: some of it was copied)
    function OuterSend(const Held: TArray<T>): Boolean;
    function OuterReceive(out Value: T): Boolean;
    // The value the last receive from the body got, made again here
    function OuterTake: T;
  public
    constructor Create(Capacity: Integer = 0);
    procedure Send(const Value: T);
    function SendMoved(var Value: T): Boolean;
    function Receive: T;
    function TrySend(const Value: T): Boolean;
    function TryReceive(out Value: T): Boolean;
    procedure Close;
    function Receiving: ISelectCase<T>;
    function Sending(const Value: T): ISelectCase;
    function GetEnumerator: TReceiverEnumerator<T>;
    property Capacity: Integer read GetCapacity;
    property Closed: Boolean read GetClosed;
  end;

  TIsolateOptions = record
    // The limit of the new isolate in bytes (0: none)
    MemoryLimit: Int64;
    // Shown in warnings and runtime information (isolates.md 12.7; '': no name)
    Name: string;
  end;

  // Starts isolates (isolates.md chapter 12). Run takes over the caller's deadlines and
  // cancellation; Detached does not (isolates.md 12.6).
  TIsolate = class abstract
  public
    class function Run(const Proc: TIsolateProc): ITask; overload; static;
    class function Run(const Proc: TIsolateProc; const Options: TIsolateOptions): ITask;
        overload; static;
    class function Run<T>(const Fn: TIsolateFunc<T>): IFuture<T>; overload; static;
    class function Run<T>(const Fn: TIsolateFunc<T>; const Options: TIsolateOptions): IFuture<T>;
        overload; static;
    class function Detached(const Proc: TIsolateProc): ITask; overload; static;
    class function Detached(const Proc: TIsolateProc; const Options: TIsolateOptions): ITask;
        overload; static;
    class function Detached<T>(const Fn: TIsolateFunc<T>): IFuture<T>; overload; static;
    class function Detached<T>(
      const Fn: TIsolateFunc<T>;
      const Options: TIsolateOptions
    ): IFuture<T>; overload; static;
    class function IsMain: Boolean; static;
    class function Number: Integer; static;
    class function Name: string; static;
  end;

  TParallelOptions = record
    // The most isolates to use (0: TCapabilities.ParallelThreads)
    MaxIsolates: Integer;
    // The items handed to an isolate at a time (0: automatic)
    ChunkSize: Integer;
  end;

  // Hands the items to the isolates of the pool and waits for them all (isolates.md chapter
  // 17).
  TParallel = class abstract
  public
    class function Map<T, R>(const Items: array of T; const Fn: TIsolateFunc<T, R>): TArray<R>;
        overload; static;
    class function Map<T, R>(
      const Items: array of T;
      const Fn: TIsolateFunc<T, R>;
      const Options: TParallelOptions
    ): TArray<R>; overload; static;
    class procedure &For(Low, High: Integer; const Proc: TIsolateProc<Integer>); overload; static;
    class procedure &For(
      Low, High: Integer;
      const Proc: TIsolateProc<Integer>;
      const Options: TParallelOptions
    ); overload; static;
  end;

implementation

uses
  Puy.Platform;

const
  ClosedChannel = 'the channel is closed';
  // The operations of ChannelOp (docs/spec/bytecode.md 2.26)
  ChanClosed = 0;
  ChanClose = 1;
  ChanReceive = 2;
  ChanReadyReceive = 3;
  ChanReadySend = 4;
  ChanResend = 7;
  ChanPutBack = 8;
  // The modes of a receive and a send: now or not at all; now or else waiting as the one case of
  // the wait; waiting as the case ChanCase + I of a select. ChanMove sends as ChanWait, with the
  // value handed over
  ChanNow = 0;
  ChanWait = 1;
  ChanCase = 2;
  ChanMove = -1;

type
  // The cases of TTask.Select on a channel.
  TReceiveCase<T> = class(TSelectCaseBase, ISelectCase<T>)
  private
    FChannel: TChannel<T>;
    FValue: T;
    // Chosen with a value, or with the channel closed
    FHasValue: Boolean;
    FClosed: Boolean;
  protected
    function Ready: Boolean; override;
    function TakeNow: Boolean; override;
    function Enlist(W: TCaseWait; Index: Integer): TWaiter; override;
    procedure Delist(E: TWaiter); override;
    procedure Chosen(E: TWaiter); override;
    procedure Reset; override;
  public
    function Value: T;
  end;

  TSendCase<T> = class(TSelectCaseBase)
  private
    FChannel: TChannel<T>;
    FValue: T;
  protected
    function Ready: Boolean; override;
    function TakeNow: Boolean; override;
    function Enlist(W: TCaseWait; Index: Integer): TWaiter; override;
    procedure Delist(E: TWaiter); override;
    procedure Chosen(E: TWaiter); override;
  end;

{ TChannel<T> }

constructor TChannel<T>.Create(Capacity: Integer);
begin
  inherited Create;
  if Capacity < 0 then
    raise EArgumentOutOfRangeException.Create(
      'TChannel.Create: capacity ' + IntToStr(Capacity) +
          ' is negative'
    );
  FCapacity := Capacity;
  SetLength(FBuffer, Capacity);
end;

function TChannel<T>.GetCapacity: Integer;
begin
  Result := FCapacity;
end;

function TChannel<T>.GetClosed: Boolean;
begin
  if FMoved then
    Result := ChannelOp(ChanClosed, FOuter, 0, 0) <> 0
  else
    Result := FClosed;
end;

procedure TChannel<T>.Push(const Value: T);
var
  I: Integer;
begin
  I := FHead + FCount;
  if I >= FCapacity then
    I := I - FCapacity;
  FBuffer[I] := Value;
  Inc(FCount);
end;

function TChannel<T>.Pop: T;
begin
  Result := FBuffer[FHead];
  FBuffer[FHead] := Default(T);
  Inc(FHead);
  if FHead = FCapacity then
    FHead := 0;
  Dec(FCount);
end;

// A waiter is taken before its value is used: one in a select with a channel outside the heap
// may have been taken by another isolate (Take is False)
function TChannel<T>.TakeValue(out Value: T): Boolean;
var
  S: TWaiter;
begin
  if FCount > 0 then
  begin
    Value := Pop;
    // The first sender waiting puts its value in the place taken
    S := FSenders.First;
    while S <> nil do
    begin
      FSenders.Drop;
      if S.Take(False) then
      begin
        Push(TValueWaiter<T>(S).Value);
        Break;
      end;
      S := FSenders.First;
    end;
    Exit(True);
  end;
  // No buffer (or an empty one): from the first sender waiting
  S := FSenders.First;
  while S <> nil do
  begin
    FSenders.Drop;
    if S.Take(False) then
    begin
      Value := TValueWaiter<T>(S).Value;
      TValueWaiter<T>(S).Value := Default(T);
      Exit(True);
    end;
    S := FSenders.First;
  end;
  Value := Default(T);
  Result := False;
end;

function TChannel<T>.PutValue(const Value: T): Boolean;
var
  R: TWaiter;
begin
  R := FReceivers.First;
  while R <> nil do
  begin
    FReceivers.Drop;
    if R.Take(False) then
    begin
      TValueWaiter<T>(R).Value := Value;
      Exit(True);
    end;
    R := FReceivers.First;
  end;
  if FCount < FCapacity then
  begin
    Push(Value);
    Exit(True);
  end;
  Result := False;
end;

function TChannel<T>.WaitIn(Send: Boolean; const V: T): TValueWaiter<T>;
var
  W: TCaseWait;
  E: TValueWaiter<T>;
begin
  W := TCaseWait.Create;
  E := TValueWaiter<T>.Create(W, 0);
  E.Value := V;
  if Send then
    FSenders.Add(E)
  else
    FReceivers.Add(E);
  try
    try
      WaitTokenWait(W.Token);
    except
      // The value was passed before the task went on: the operation is done, and a deadline
      // or a cancellation raises at the next wait instead (docs/spec/tasks.md 7.1). Woken by
      // Close, the deadline or the cancellation goes first
      if (W.Chosen < 0) or W.Closed then
        raise;
    end;
  finally
    if W.Chosen < 0 then
      if Send then
        FSenders.Remove(E)
      else
        FReceivers.Remove(E);
  end;
  if W.Chosen < 0 then
  begin
    // Something may still refer to the waiter: it lets go of the value, whose contents move
    // only when nothing else refers to them (isolates.md 3.2)
    E.Value := Default(T);
    Exit(nil);
  end;
  if Send and W.Closed then
    raise EChannelClosed.Create(ClosedChannel);
  Result := E;
end;

function TChannel<T>.SendWithin(const Value: T): Boolean;
begin
  while not FMoved do
  begin
    if FClosed then
      raise EChannelClosed.Create(ClosedChannel);
    if PutValue(Value) or (WaitIn(True, Value) <> nil) then
      Exit(True);
  end;
  Result := False;
end;

procedure TChannel<T>.Send(const Value: T);
var
  V: T;
begin
  // SendWithin, without the call: this is what the tasks of an isolate run
  while not FMoved do
  begin
    if FClosed then
      raise EChannelClosed.Create(ClosedChannel);
    if PutValue(Value) or (WaitIn(True, Value) <> nil) then
      Exit;
  end;
  V := Value;
  SendOwned(V);
end;

procedure TChannel<T>.SendOwned(var Value: T);
var
  Held: TArray<T>;
begin
  if not FMoved and SendWithin(Value) then
    Exit;
  // As Hold does, without the call: no value that can hold an object is handed over here
  SetLength(Held, 1);
  Held[0] := Value;
  Value := Default(T);
  OuterSend(Held);
end;

// Hold and SendHeld are routines of their own, so that the temporary variables a record that can
// hold an object is read into are gone when SendMoved goes on to OuterSend, which moves only what
// nothing else refers to
class function TChannel<T>.Hold(var Value: T): TArray<T>;
begin
  SetLength(Result, 1);
  Result[0] := Value;
  Value := Default(T);
end;

function TChannel<T>.SendHeld(const Held: TArray<T>): Boolean;
begin
  Result := SendWithin(Held[0]);
end;

function TChannel<T>.SendMoved(var Value: T): Boolean;
var
  Held: TArray<T>;
begin
  // The variable is empty while the task waits, wherever the channel is (isolates.md 3.2)
  Held := Hold(Value);
  try
    if not FMoved and SendHeld(Held) then
      Exit(True);
    Result := OuterSend(Held);
  except
    // Not a plain read: other tasks may have filled the isolate's memory while this one waited
    Value := ChannelHeld(Held[0]);
    raise;
  end;
end;

function TChannel<T>.ReceiveOrEnd(out Value: T): Boolean;
var
  E: TValueWaiter<T>;
begin
  while not FMoved do
  begin
    if TakeValue(Value) then
      Exit(True);
    if FClosed then
      Exit(False);
    E := WaitIn(False, Default(T));
    if E <> nil then
    begin
      Value := E.Value;
      Exit(not E.Wait.Closed);
    end;
    // Woken by the channel moving out of the heap (isolates.md 14.1): received there instead
  end;
  Result := OuterReceive(Value);
end;

function TChannel<T>.Receive: T;
begin
  if not ReceiveOrEnd(Result) then
    raise EChannelClosed.Create(ClosedChannel);
end;

function TChannel<T>.TrySend(const Value: T): Boolean;
var
  A: TArray<T>;
  R: Integer;
begin
  if FMoved then
  begin
    SetLength(A, 1);
    A[0] := Value;
    R := ChannelSend(FOuter, ChanNow, 0, A);
    if R < 0 then
      raise EChannelClosed.Create(ClosedChannel);
    Exit(R > 0);
  end;
  if FClosed then
    raise EChannelClosed.Create(ClosedChannel);
  Result := PutValue(Value);
end;

function TChannel<T>.TryReceive(out Value: T): Boolean;
begin
  if FMoved then
  begin
    if ChannelOp(ChanReceive, FOuter, 0, ChanNow) > 0 then
    begin
      Value := OuterTake;
      Exit(True);
    end;
    Value := Default(T);
    Exit(False);
  end;
  Result := TakeValue(Value);
end;

procedure TChannel<T>.Close;
var
  W: TWaiter;
begin
  if FMoved then
  begin
    ChannelOp(ChanClose, FOuter, 0, 0);
    Exit;
  end;
  if FClosed then
    Exit;
  FClosed := True;
  // The receivers waiting find no value (the buffer is empty while they wait), and the
  // senders' values are not sent
  W := FReceivers.First;
  while W <> nil do
  begin
    FReceivers.Drop;
    W.Take(True);
    W := FReceivers.First;
  end;
  W := FSenders.First;
  while W <> nil do
  begin
    FSenders.Drop;
    W.Take(True);
    W := FSenders.First;
  end;
end;

function TChannel<T>.OuterTake: T;
var
  A: TArray<T>;
begin
  // A value travels as a dynamic array of one element (A only gives the type)
  A := nil;
  A := ChannelTake(FOuter, A);
  Result := A[0];
end;

function TChannel<T>.OuterSend(const Held: TArray<T>): Boolean;
var
  W: TCaseWait;
  R: Int64;
begin
  Result := True;
  try
    W := TCaseWait.Create;
    R := ChannelSend(FOuter, ChanMove, W.Token, Held);
    if R >= 2 then
    begin
      Result := False;
      R := R - 2;
    end;
    while R = 0 do
    begin
      // In the queue of the body: another isolate takes the value, or closes the channel
      W.Outer := True;
      try
        WaitTokenWait(W.Token);
      except
        // Taken before the task went on: sent, and the deadline or the cancellation raises at
        // the next wait (docs/spec/tasks.md 7.1)
        W.Settle;
        if (W.Chosen < 0) or W.Closed then
          raise;
      end;
      W.Settle;
      if W.Chosen >= 0 then
      begin
        if W.Closed then
          raise EChannelClosed.Create(ClosedChannel);
        Exit;
      end;
      // Woken without being taken (every other isolate let go of the channel, or another channel
      // of this isolate moved out): the same packet again, as Held is empty now
      W := TCaseWait.Create;
      R := ChannelOp(ChanResend, FOuter, W.Token, 0);
    end;
    if R < 0 then
      raise EChannelClosed.Create(ClosedChannel);
  except
    // Not sent: what moved goes back into the value in Held
    ChannelOp(ChanPutBack, FOuter, 0, 0);
    raise;
  end;
end;

function TChannel<T>.OuterReceive(out Value: T): Boolean;
var
  W: TCaseWait;
  R: Int64;
begin
  Result := False;
  Value := Default(T);
  while True do
  begin
    W := TCaseWait.Create;
    R := ChannelOp(ChanReceive, FOuter, W.Token, ChanWait);
    if R > 0 then
    begin
      Value := OuterTake;
      Exit(True);
    end;
    if R < 0 then
    begin
      Value := Default(T);
      Exit(False);
    end;
    W.Outer := True;
    try
      WaitTokenWait(W.Token);
    except
      W.Settle;
      if (W.Chosen < 0) or W.Closed then
        raise;
    end;
    W.Settle;
    if W.Chosen >= 0 then
    begin
      if W.Closed then
      begin
        Value := Default(T);
        Exit(False);
      end;
      Value := OuterTake;
      Exit(True);
    end;
  end;
end;

function TChannel<T>.Receiving: ISelectCase<T>;
var
  C: TReceiveCase<T>;
begin
  C := TReceiveCase<T>.Create;
  C.FChannel := Self;
  Result := C;
end;

function TChannel<T>.Sending(const Value: T): ISelectCase;
var
  C: TSendCase<T>;
begin
  C := TSendCase<T>.Create;
  C.FChannel := Self;
  C.FValue := Value;
  Result := C;
end;

function TChannel<T>.GetEnumerator: TReceiverEnumerator<T>;
begin
  Result := Default(TReceiverEnumerator<T>);
  Result.FChannel := Self;
end;

{ TReceiverEnumerator<T> }

class function TReceiverEnumerator<T>.Create(const Receiver: IReceiver<T>): TReceiverEnumerator<T>;
begin
  if Receiver = nil then
    raise EArgumentNilException.Create('TReceiverEnumerator.Create: the receiver is nil');
  Result := Default(TReceiverEnumerator<T>);
  if Receiver is TChannel<T> then
    Result.FChannel := TChannel<T>(Receiver)
  else
    Result.FReceiver := Receiver;
end;

function TReceiverEnumerator<T>.MoveNext: Boolean;
begin
  // Ends when the channel is closed and empty, instead of EChannelClosed
  if FChannel <> nil then
    Exit(FChannel.ReceiveOrEnd(FCurrent));
  try
    FCurrent := FReceiver.Receive;
  except
    on EChannelClosed do
    begin
      FCurrent := Default(T);
      Exit(False);
    end;
  end;
  Result := True;
end;

{ TReceiveCase<T> }

function TReceiveCase<T>.Ready: Boolean;
begin
  if FChannel.FMoved then
    Exit(ChannelOp(ChanReadyReceive, FChannel.FOuter, 0, 0) <> 0);
  Result := (FChannel.FCount > 0) or (FChannel.FSenders.First <> nil) or FChannel.FClosed;
end;

function TReceiveCase<T>.TakeNow: Boolean;
var
  R: Int64;
begin
  Result := True;
  if FChannel.FMoved then
  begin
    R := ChannelOp(ChanReceive, FChannel.FOuter, 0, ChanNow);
    if R = 0 then
      Exit(False);
    if R > 0 then
    begin
      FValue := FChannel.OuterTake;
      FHasValue := True;
    end
    else
      FClosed := True;
    Exit;
  end;
  if FChannel.TakeValue(FValue) then
    FHasValue := True
  else if FChannel.FClosed then
    FClosed := True
  else
    Result := False;
end;

function TReceiveCase<T>.Enlist(W: TCaseWait; Index: Integer): TWaiter;
begin
  Result := TValueWaiter<T>.Create(W, Index);
  if FChannel.FMoved then
  begin
    // In the queue of the body; the entry stays out of the channel's queues
    TValueWaiter<T>(Result).Outer := True;
    W.Outer := True;
    ChannelOp(ChanReceive, FChannel.FOuter, W.Token, ChanCase + Index);
    Exit;
  end;
  FChannel.FReceivers.Add(Result);
end;

procedure TReceiveCase<T>.Delist(E: TWaiter);
begin
  // An entry in a body left it when the wait settled
  if not TValueWaiter<T>(E).Outer then
    FChannel.FReceivers.Remove(E);
end;

procedure TReceiveCase<T>.Chosen(E: TWaiter);
begin
  if E.Wait.Closed then
    FClosed := True
  else
  begin
    if TValueWaiter<T>(E).Outer then
      FValue := FChannel.OuterTake
    else
      FValue := TValueWaiter<T>(E).Value;
    FHasValue := True;
  end;
end;

procedure TReceiveCase<T>.Reset;
begin
  FValue := Default(T);
  FHasValue := False;
  FClosed := False;
end;

function TReceiveCase<T>.Value: T;
begin
  if FClosed then
    raise EChannelClosed.Create(ClosedChannel);
  if not FHasValue then
    raise EInvalidOperation.Create('the receive case was not chosen by the last TTask.Select');
  Result := FValue;
end;

{ TSendCase<T> }

function TSendCase<T>.Ready: Boolean;
begin
  if FChannel.FMoved then
    Exit(ChannelOp(ChanReadySend, FChannel.FOuter, 0, 0) <> 0);
  Result := FChannel.FClosed or (FChannel.FReceivers.First <> nil) or
      (FChannel.FCount < FChannel.FCapacity);
end;

function TSendCase<T>.TakeNow: Boolean;
var
  A: TArray<T>;
  R: Integer;
begin
  if FChannel.FMoved then
  begin
    SetLength(A, 1);
    A[0] := FValue;
    R := ChannelSend(FChannel.FOuter, ChanNow, 0, A);
    if R < 0 then
      raise EChannelClosed.Create(ClosedChannel);
    Exit(R > 0);
  end;
  if FChannel.FClosed then
    raise EChannelClosed.Create(ClosedChannel);
  Result := FChannel.PutValue(FValue);
end;

function TSendCase<T>.Enlist(W: TCaseWait; Index: Integer): TWaiter;
var
  E: TValueWaiter<T>;
  A: TArray<T>;
begin
  E := TValueWaiter<T>.Create(W, Index);
  Result := E;
  if FChannel.FMoved then
  begin
    E.Outer := True;
    W.Outer := True;
    SetLength(A, 1);
    A[0] := FValue;
    ChannelSend(FChannel.FOuter, ChanCase + Index, W.Token, A);
    Exit;
  end;
  E.Value := FValue;
  FChannel.FSenders.Add(E);
end;

procedure TSendCase<T>.Delist(E: TWaiter);
begin
  if not TValueWaiter<T>(E).Outer then
    FChannel.FSenders.Remove(E);
end;

procedure TSendCase<T>.Chosen(E: TWaiter);
begin
  if E.Wait.Closed then
    raise EChannelClosed.Create(ClosedChannel);
end;

type
  // The future of an isolate the program started (isolates.md 14.2): a task of this isolate
  // waits outside the isolate until the other one placed its result, and makes it again here.
  // The task holds the future until then, so the result is read once and kept. Canceled, the
  // task sends the isolate the cancellation (isolates.md 12.6).
  TIsolateTask = class(TTaskCore)
  private
    // The body of the isolate (isolates.md 8.1)
    FBody: TFrozenRef;
  protected
    procedure Execute; override;
    procedure RethrowTrace(E: Exception); override;
    procedure Unretrieved(E: Exception); override;
    procedure GaveUp; override;
  end;

  TIsolateFuture<T> = class(TIsolateTask, IFuture<T>)
  private
    FValue: T;
  protected
    procedure Execute; override;
  public
    function Value: T;
  end;

{ TIsolateTask }

procedure TIsolateTask.Execute;
begin
  // Raises the exception the isolate failed with, made again here. A deadline or a
  // cancellation of the task (the scope of TIsolate.Run, Cancel, the end of the program) is sent
  // on to the isolate, and the wait goes on for its result (isolates.md 12.6)
  IsolateAwait(FBody);
end;

procedure TIsolateTask.GaveUp;
begin
  // The caller of Value / Wait gave up waiting (its deadline, a cancellation): the isolate is
  // sent a cancellation too, not when WaitForAll, WaitForAny or Select gives up (isolates.md
  // 12.6)
  IsolateCancel(FBody);
end;

procedure TIsolateTask.RethrowTrace(E: Exception);
begin
  IsolateRethrowTrace(E);
end;

procedure TIsolateTask.Unretrieved(E: Exception);
begin
  // Not W0030: an exception of another isolate never read is W0032 (isolates.md 13.5)
  inherited Unretrieved(nil);
  if E <> nil then
    IsolateUnretrieved(FBody, E);
end;

{ TIsolateFuture<T> }

procedure TIsolateFuture<T>.Execute;
begin
  inherited Execute;
  FValue := IsolateGetResult(FBody, FValue);
end;

function TIsolateFuture<T>.Value: T;
begin
  WaitForValue;
  RaiseError;
  Result := FValue;
end;

{ TIsolate }

const
  RunName = 'TIsolate.Run';
  DetachedName = 'TIsolate.Detached';
  // The scope the task waiting for an isolate starts under (docs/spec/bytecode.md 2.25): none,
  // or the caller's
  NoScope = 0;
  CurrentScope = -1;
  // Whether an isolate keeps all the frames of where it was started, for the warnings
  // (isolates.md 12.7): a debug build only
  {$IFDEF RELEASE}
  FullStartTrace = False;
  {$ELSE}
  FullStartTrace = True;
{$ENDIF}

procedure CheckStart(Assigned: Boolean; const Options: TIsolateOptions; const Name: string);
begin
  if not Assigned then
    raise EArgumentNilException.Create(Name + ': the procedure is nil');
  if Options.MemoryLimit < 0 then
    raise EArgumentOutOfRangeException.Create(
      Name + ': memory limit ' +
          IntToStr(Options.MemoryLimit) + ' is negative'
    );
end;

function StartTask(
  const Proc: TIsolateProc;
  const Options: TIsolateOptions;
  const Name: string;
  Scope: Int64
): ITask;
var
  C: TIsolateTask;
begin
  CheckStart(Assigned(Proc), Options, Name);
  C := TIsolateTask.Create;
  Result := C;
  C.FBody := IsolateSpawn(Proc, Options.MemoryLimit, FullStartTrace, Options.Name);
  C.Start(Scope);
end;

class function TIsolate.Run(const Proc: TIsolateProc): ITask;
begin
  Result := StartTask(Proc, Default(TIsolateOptions), RunName, CurrentScope);
end;

class function TIsolate.Run(const Proc: TIsolateProc; const Options: TIsolateOptions): ITask;
begin
  Result := StartTask(Proc, Options, RunName, CurrentScope);
end;

class function TIsolate.Run<T>(const Fn: TIsolateFunc<T>): IFuture<T>;
begin
  Result := Run<T>(Fn, Default(TIsolateOptions));
end;

class function TIsolate.Run<T>(
  const Fn: TIsolateFunc<T>;
  const Options: TIsolateOptions
): IFuture<T>;
var
  F: TIsolateFuture<T>;
begin
  CheckStart(Assigned(Fn), Options, RunName);
  F := TIsolateFuture<T>.Create;
  Result := F;
  F.FBody := IsolateSpawn(Fn, Options.MemoryLimit, FullStartTrace, Options.Name);
  F.Start(CurrentScope);
end;

class function TIsolate.Detached(const Proc: TIsolateProc): ITask;
begin
  Result := StartTask(Proc, Default(TIsolateOptions), DetachedName, NoScope);
end;

class function TIsolate.Detached(const Proc: TIsolateProc; const Options: TIsolateOptions): ITask;
begin
  Result := StartTask(Proc, Options, DetachedName, NoScope);
end;

class function TIsolate.Detached<T>(const Fn: TIsolateFunc<T>): IFuture<T>;
begin
  Result := Detached<T>(Fn, Default(TIsolateOptions));
end;

class function TIsolate.Detached<T>(
  const Fn: TIsolateFunc<T>;
  const Options: TIsolateOptions
): IFuture<T>;
var
  F: TIsolateFuture<T>;
begin
  CheckStart(Assigned(Fn), Options, DetachedName);
  F := TIsolateFuture<T>.Create;
  Result := F;
  F.FBody := IsolateSpawn(Fn, Options.MemoryLimit, FullStartTrace, Options.Name);
  F.Start(NoScope);
end;

class function TIsolate.IsMain: Boolean;
begin
  Result := IsolateInfo(0) <> 0;
end;

class function TIsolate.Number: Integer;
begin
  Result := Integer(IsolateInfo(1));
end;

class function TIsolate.Name: string;
begin
  Result := IsolateName;
end;

{ TParallel }

const
  MapName = 'TParallel.Map';
  ForName = 'TParallel.For';
  // The operations of PoolOp (docs/spec/bytecode.md 2.26)
  PoolNested = 0;
  PoolBegin = 1;
  PoolCancel = 2;
  PoolEnd = 3;
  PoolOutcome = 4;
  PoolJobScope = 5;
  PoolJobCanceled = 6;
  PoolRetire = 7;
  PoolSettle = 8;
  // What PoolTake makes again
  TakeRunner = 0;
  TakeFunc = 1;
  TakeItems = 2;
  TakeValue = 3;
  TakeError = 4;
  // How a chunk ended (PoolPut), and what PoolOp answers of the chunk read last
  PutValue = 0;
  PutFailed = 1;
  PutCanceled = 2;
  OutcomeValue = 0;
  OutcomeFailed = 1;
  // How long an isolate of the pool waits for a chunk before it ends (isolates.md 17.4)
  PoolIdleNanos = Int64(30) * 1000000000;

type
  // One call of Map / For (isolates.md 17.2, 17.3): hands the chunks to the pool and reads
  // what they ended with.
  TBatch = class abstract(TRefObject)
  protected
    FId: Int64;
    // The number of chunks, and of the items in each (the last one may have fewer). A range of
    // For may need more than High(Integer) chunks
    FChunks: Int64;
    FSize: Int64;
    procedure Submit(Index: Int64); virtual; abstract;
    procedure Collect(Index: Int64); virtual; abstract;
  public
    procedure Plan(Count: Int64; const Options: TParallelOptions; out Isolates: Integer);
    procedure Run(Isolates: Integer);
  end;

  TMapBatch<T, R> = class(TBatch)
  private
    FItems: TArray<T>;
    FFn: TIsolateFunc<T, R>;
    FResult: TArray<R>;
  protected
    procedure Submit(Index: Int64); override;
    procedure Collect(Index: Int64); override;
  end;

  TForBatch = class(TBatch)
  private
    FLow: Int64;
    FHigh: Int64;
    FProc: TIsolateProc<Integer>;
  protected
    procedure Submit(Index: Int64); override;
    procedure Collect(Index: Int64); override;
  end;

  // What an isolate of the pool runs for a chunk of Map / For: it takes the function and the
  // items of its chunk, and hands the results back.
  TMapWork<T, R> = class abstract
  private
    class function Compute(
      const Items: TArray<T>;
      const Fn: TIsolateFunc<T, R>
    ): TArray<R>; static;
  public
    class procedure Run; static;
  end;

  TForWork = class abstract
  public
    class procedure Run; static;
  end;

procedure PoolMain; forward;

procedure CheckParallel(
  Assigned: Boolean;
  const Options: TParallelOptions;
  const Name, What: string
);
begin
  if not Assigned then
    raise EArgumentNilException.Create(Name + ': the ' + What + ' is nil');
  if Options.MaxIsolates < 0 then
    raise EArgumentOutOfRangeException.Create(
      Name + ': MaxIsolates ' +
          IntToStr(Options.MaxIsolates) + ' is negative'
    );
  if Options.ChunkSize < 0 then
    raise EArgumentOutOfRangeException.Create(
      Name + ': ChunkSize ' +
          IntToStr(Options.ChunkSize) + ' is negative'
    );
end;

// Whether Map / For runs in order in the calling isolate, without copying (isolates.md 17.4): in
// an isolate of a pool, and when no more than one isolate runs at a time unless MaxIsolates
// asks for the pool.
function InPlace(const Options: TParallelOptions): Boolean;
begin
  Result := (PoolOp(PoolNested, 0) <> 0) or
      ((Options.MaxIsolates = 0) and (TCapabilities.ParallelThreads = 1));
end;

{ TBatch }

procedure TBatch.Plan(Count: Int64; const Options: TParallelOptions; out Isolates: Integer);
var
  Size, Chunks: Int64;
begin
  Isolates := Options.MaxIsolates;
  if Isolates = 0 then
    Isolates := TCapabilities.ParallelThreads;
  // Four chunks for each isolate, so that one slow chunk does not hold the others back
  Size := Options.ChunkSize;
  if Size = 0 then
  begin
    Size := (Count + Int64(Isolates) * 4 - 1) div (Int64(Isolates) * 4);
    if Size < 1 then
      Size := 1;
  end;
  Chunks := (Count + Size - 1) div Size;
  FSize := Size;
  FChunks := Chunks;
  if Chunks < Isolates then
    Isolates := Integer(Chunks);
end;

procedure TBatch.Run(Isolates: Integer);
var
  Next, K: Int64;
  Running: Integer;
  First, E: Exception;
begin
  First := nil;
  FId := PoolOp(PoolBegin, Ord(FullStartTrace));
  try
    Next := 0;
    Running := 0;
    while True do
    begin
      // After a failure, the chunks not handed out yet are not (isolates.md 17.3)
      while (First = nil) and (Running < Isolates) and (Next < FChunks) do
      begin
        Submit(Next);
        Inc(Next);
        Inc(Running);
      end;
      if Running = 0 then
        Break;
      // A deadline or a cancellation of the caller raises here: the chunks still running are
      // canceled (PoolEnd), and not waited for
      K := PoolAwait(FId);
      Dec(Running);
      case PoolOp(PoolOutcome, FId) of
        OutcomeValue:
          if First = nil then
            Collect(K);
        OutcomeFailed:
        begin
          E := nil;
          E := PoolTake(TakeError, FId, E);
          // The first in the order they came, the others in its Suppressed; the chunks
          // still running are canceled and waited for
          if First = nil then
          begin
            First := E;
            PoolOp(PoolCancel, FId);
          end
          else
          begin
            IsolateRethrowTrace(E);
            AddSuppressed(First, E);
          end;
        end;
      end;
    end;
  finally
    PoolOp(PoolEnd, FId);
  end;
  if First <> nil then
  begin
    IsolateRethrowTrace(First);
    raise First;
  end;
end;

{ TMapBatch<T, R> }

procedure TMapBatch<T, R>.Submit(Index: Int64);
var
  Main, Runner: TIsolateProc;
  Slice: TArray<T>;
  Start, N, I: Integer;
begin
  Main := PoolMain;
  Runner := TMapWork<T, R>.Run;
  // Within the items: a Map has at most High(Integer) of them
  Start := Integer(Index * FSize);
  N := Length(FItems) - Start;
  if N > FSize then
    N := Integer(FSize);
  SetLength(Slice, N);
  for I := 0 to N - 1 do
    Slice[I] := FItems[Start + I];
  PoolSubmit(FId, Index, Main, Runner, FFn, Slice);
end;

procedure TMapBatch<T, R>.Collect(Index: Int64);
var
  Part: TArray<R>;
  Start, I: Integer;
begin
  Part := nil;
  Part := PoolTake(TakeValue, FId, Part);
  Start := Integer(Index * FSize);
  for I := 0 to High(Part) do
    FResult[Start + I] := Part[I];
end;

{ TForBatch }

procedure TForBatch.Submit(Index: Int64);
var
  Main, Runner: TIsolateProc;
  Range: TArray<Integer>;
  Start, Stop: Int64;
begin
  Main := PoolMain;
  Runner := TForWork.Run;
  Start := FLow + Index * FSize;
  Stop := Start + FSize - 1;
  if Stop > FHigh then
    Stop := FHigh;
  SetLength(Range, 2);
  Range[0] := Integer(Start);
  Range[1] := Integer(Stop);
  PoolSubmit(FId, Index, Main, Runner, FProc, Range);
end;

procedure TForBatch.Collect(Index: Int64);
begin
end;

{ TMapWork<T, R> }

// The results of the items. A routine of its own, so that the temporary variable that held the
// last record Fn returned is gone when Run hands the results back: PoolPut moves only what
// nothing else refers to (isolates.md 3.2).
class function TMapWork<T, R>.Compute(
  const Items: TArray<T>;
  const Fn: TIsolateFunc<T, R>
): TArray<R>;
var
  I: Integer;
begin
  Result := nil;
  SetLength(Result, Length(Items));
  for I := 0 to High(Items) do
    Result[I] := Fn(Items[I]);
end;

class procedure TMapWork<T, R>.Run;
var
  Fn: TIsolateFunc<T, R>;
  Items: TArray<T>;
  Results: TArray<R>;
begin
  Fn := nil;
  Fn := PoolTake(TakeFunc, 0, Fn);
  Items := nil;
  Items := PoolTake(TakeItems, 0, Items);
  Results := Compute(Items, Fn);
  // Moves their contents: Results is not read after this
  PoolPut(PutValue, Results);
end;

{ TForWork }

class procedure TForWork.Run;
var
  Proc: TIsolateProc<Integer>;
  Range: TArray<Integer>;
  I: Integer;
begin
  Proc := nil;
  Proc := PoolTake(TakeFunc, 0, Proc);
  Range := nil;
  Range := PoolTake(TakeItems, 0, Range);
  for I := Range[0] to Range[1] do
    Proc(I);
  Range := nil;
  PoolPut(PutValue, Range);
end;

// The next chunk of an isolate of the pool (False: it retired after the idle time; isolates.md
// 17.4). Without a clock there is no idle time: it waits until it is canceled.
function PoolNext: Boolean;
var
  Timed: Boolean;
begin
  Result := False;
  while True do
  begin
    try
      ScopePush(PoolIdleNanos, False);
      Timed := True;
    except
      on ENotSupportedException do
        Timed := False;
    end;
    try
      try
        Exit(PoolAwait(0) <> 0);
      except
        // Unless a chunk came meanwhile, which is taken next
        on ETimeoutError do
          if PoolOp(PoolRetire, 0) <> 0 then
            Exit(False);
      end;
    finally
      if Timed then
        ScopePop;
    end;
  end;
end;

// Runs the chunk taken (isolates.md 17.3, 17.4): in a scope the caller cancels, and the tasks
// it left are canceled and waited for before the next chunk.
procedure PoolRunChunk;
var
  Runner: TIsolateProc;
  T: Int64;
begin
  Runner := nil;
  Runner := PoolTake(TakeRunner, 0, Runner);
  PoolOp(PoolJobScope, ScopePush(-1, False));
  try
    try
      Runner();
    except
      on E: Exception do
        if (E is ECanceledError) and (PoolOp(PoolJobCanceled, 0) <> 0) then
          PoolPut(PutCanceled, E)
        else
          PoolPut(PutFailed, E);
    end;
  finally
    ScopePop;
  end;
  Runner := nil;
  T := PoolOp(PoolSettle, 0);
  while T <> 0 do
  begin
    WaitTokenWaitFor(WaitTokenNew, T);
    T := PoolOp(PoolSettle, 0);
  end;
end;

// The entry of the isolates of the pool (isolates.md 17.4; PoolSubmit starts them with it): one
// chunk after another until the idle time passes with none, or the isolate is
// canceled (the program or the isolate whose pool it is ends).
procedure PoolMain;
begin
  try
    while PoolNext do
      PoolRunChunk;
  except
    on ECanceledError do
    begin
    end;
  end;
end;

class function TParallel.Map<T, R>(
  const Items: array of T;
  const Fn: TIsolateFunc<T, R>
): TArray<R>;
begin
  Result := Map<T, R>(Items, Fn, Default(TParallelOptions));
end;

class function TParallel.Map<T, R>(
  const Items: array of T;
  const Fn: TIsolateFunc<T, R>;
  const Options: TParallelOptions
): TArray<R>;
var
  B: TMapBatch<T, R>;
  Isolates, I: Integer;
begin
  Result := nil;
  CheckParallel(Assigned(Fn), Options, MapName, 'function');
  if Length(Items) = 0 then
    Exit;
  SetLength(Result, Length(Items));
  // In an isolate of a pool, or with one thread: in order here, without copying (isolates.md
  // 17.4)
  if InPlace(Options) then
  begin
    for I := 0 to High(Items) do
      Result[I] := Fn(Items[I]);
    Exit;
  end;
  B := TMapBatch<T, R>.Create;
  SetLength(B.FItems, Length(Items));
  for I := 0 to High(Items) do
    B.FItems[I] := Items[I];
  B.FFn := Fn;
  B.FResult := Result;
  B.Plan(Length(Items), Options, Isolates);
  B.Run(Isolates);
end;

class procedure TParallel.&For(Low, High: Integer; const Proc: TIsolateProc<Integer>);
begin
  &For(Low, High, Proc, Default(TParallelOptions));
end;

class procedure TParallel.&For(
  Low, High: Integer;
  const Proc: TIsolateProc<Integer>;
  const Options: TParallelOptions
);
var
  B: TForBatch;
  Isolates, I: Integer;
begin
  CheckParallel(Assigned(Proc), Options, ForName, 'procedure');
  if Low > High then
    Exit;
  if InPlace(Options) then
  begin
    for I := Low to High do
      Proc(I);
    Exit;
  end;
  B := TForBatch.Create;
  B.FLow := Low;
  B.FHigh := High;
  B.FProc := Proc;
  B.Plan(Int64(High) - Low + 1, Options, Isolates);
  B.Run(Isolates);
end;

{ TShared<T> }

// A call with a temporary value is lowered in place, handing the value over (isolates.md 5.2);
// this body copies AValue
class function TShared<T>.Create(AValue: T): TShared<T>;
begin
  Result := Default(TShared<T>);
  Result.FRoot := SharedCreate(AValue);
end;

// S.Value never calls this: the compiler reads the frozen value in place (isolates.md 5.3)
function TShared<T>.GetValue: T;
begin
  Result := Value;
end;

function TShared<T>.GetIsEmpty: Boolean;
begin
  Result := FrozenId(FRoot) = 0;
end;

end.
