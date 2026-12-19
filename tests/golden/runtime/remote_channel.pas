program RemoteChannel;

// TRemoteChannel<T> over memory streams: the same functions take a TChannel<T> and a
// TRemoteChannel<T> through ISender<T> / IReceiver<T>; Close, the end of for-in and
// EChannelClosed work as for TChannel<T>; a message that does not make a T leaves the channel
// usable; TryReceive takes only what the buffer holds; the connection closes once both
// directions ended.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Messages, Puy.IO.Channels,
  Puy.Serialization, Puy.Cbor;

type
  TJob = record
    Name: string;
    Size: Integer;
  end;

  // Keeps its bytes after Close, so that the case can read what was written.
  TKeptStream = class(TMemoryStream)
  public
    Name: string;
    procedure Close; override;
  end;

  // A receiver of its own: three numbers, then EChannelClosed.
  TCountdown = class(TRefObject, IReceiver<Integer>)
  private
    FLeft: Integer;
  public
    function Receive: Integer;
    function TryReceive(out Value: Integer): Boolean;
    function GetEnumerator: TReceiverEnumerator<Integer>;
  end;

procedure TKeptStream.Close;
begin
  WriteLn(Name, ' closed');
end;

function TCountdown.Receive: Integer;
begin
  if FLeft = 0 then
    raise EChannelClosed.Create('no more');
  Result := FLeft;
  Dec(FLeft);
end;

function TCountdown.TryReceive(out Value: Integer): Boolean;
begin
  Result := FLeft > 0;
  Value := 0;
  if Result then
    Value := Receive;
end;

function TCountdown.GetEnumerator: TReceiverEnumerator<Integer>;
begin
  Result := TReceiverEnumerator<Integer>.Create(Self);
end;

function Job(const Name: string; Size: Integer): TJob;
begin
  Result := Default(TJob);
  Result.Name := Name;
  Result.Size := Size;
end;

procedure Produce(const Jobs: ISender<TJob>);
begin
  Jobs.Send(Job('a.png', 10));
  Jobs.Send(Job('b.png', 20));
  Jobs.Close;
end;

procedure Consume(const Title: string; const Jobs: IReceiver<TJob>);
begin
  for var J in Jobs do
    WriteLn(Title, ': ', J.Name, ' ', J.Size);
  WriteLn(Title, ': end');
end;

function Kept(const Name: string): TKeptStream;
begin
  Result := TKeptStream.Create;
  Result.Name := Name;
end;

begin
  // The same two functions on a channel within the isolate and on a remote one.
  var Local := TChannel<TJob>.Create(4);
  Produce(Local);
  Consume('local', Local);

  var Wire := Kept('wire');
  var Writer := TRemoteChannel<TJob>.Create(Kept('unused input'), Wire);
  Produce(Writer);
  try
    Writer.Send(Job('late', 0));
  except
    on E: EChannelClosed do WriteLn('send after close: ', E.ClassName, ': ', E.Message);
  end;
  Writer.Close;
  WriteLn('wire bytes: ', Wire.Size);

  Wire.Position := 0;
  var Reader := TRemoteChannel<TJob>.Create(Wire, Kept('reply'));
  var First := Default(TJob);
  // Nothing has been read yet, so nothing is buffered.
  WriteLn('try before reading: ', Reader.TryReceive(First));
  First := Reader.Receive;
  WriteLn('receive: ', First.Name, ' ', First.Size);
  // The first read took the rest of the stream into the buffer.
  WriteLn('try after reading: ', Reader.TryReceive(First), ' ', First.Name);
  WriteLn('try at the end: ', Reader.TryReceive(First));
  Consume('remote', Reader);
  try
    Reader.Receive;
  except
    on E: EChannelClosed do WriteLn('receive after the end: ', E.Message);
  end;
  // This side has not closed yet: the connection stays open until it does.
  Reader.Close;
  Reader.Close;

  // A side that closed first and takes the rest with TryReceive alone: taking the end of
  // messages from the buffer closes the connection too.
  var Wire2 := Kept('wire 2');
  var Writer2 := TRemoteChannel<TJob>.Create(Kept('unused input 2'), Wire2);
  Produce(Writer2);
  Wire2.Position := 0;
  var Polling := TRemoteChannel<TJob>.Create(Wire2, Kept('polling reply'));
  Polling.Close;
  First := Polling.Receive;
  WriteLn('polling: ', First.Name);
  while Polling.TryReceive(First) do
    WriteLn('polling: ', First.Name);
  WriteLn('polling: end');

  // A message that does not make a TJob: the error, then the next message.
  var Mixed := Kept('mixed');
  var Raw: IMessageConnection := TMessageStream.Create(Kept('unused'), Mixed);
  Raw.SendMessage(TEncoding.UTF8.GetBytes('not cbor'));
  Raw.SendMessage(TCbor.Serialize<Integer>(42));
  Raw.SendMessage(TCbor.Serialize<TJob>(Job('c.png', 30)));
  Raw.CloseSend;
  Mixed.Position := 0;
  var Strict := TRemoteChannel<TJob>.Create(Mixed, Kept('strict reply'));
  for var I := 1 to 3 do
    try
      var J := Strict.Receive;
      WriteLn('strict: ', J.Name, ' ', J.Size);
    except
      on E: ESerializationError do WriteLn('strict: ', E.ClassName);
    end;
  Strict.Close;
  Consume('strict', Strict);

  // TReceiverEnumerator<T>.Create on a TChannel<T> passed as an IReceiver<T>: the channel is
  // received from directly, and the enumeration ends when it is closed and empty.
  var Numbers2 := TChannel<Integer>.Create(3);
  Numbers2.Send(7);
  Numbers2.Send(8);
  Numbers2.Close;
  var Direct := TReceiverEnumerator<Integer>.Create(Numbers2);
  while Direct.MoveNext do
    WriteLn('direct: ', Direct.Current);
  WriteLn('direct: end, again ', Direct.MoveNext);

  // A receiver of the program's own goes through the same for-in.
  var Countdown := TCountdown.Create;
  Countdown.FLeft := 3;
  var Numbers: IReceiver<Integer> := Countdown;
  for var N in Numbers do
    WriteLn('countdown: ', N);

  // Nil arguments
  try
    TRemoteChannel<TJob>.Create(IMessageConnection(nil));
  except
    on E: EArgumentNilException do WriteLn(E.Message);
  end;
  try
    TRemoteChannel<TJob>.Create(TStream(nil));
  except
    on E: EArgumentNilException do WriteLn(E.Message);
  end;
  try
    TReceiverEnumerator<Integer>.Create(nil);
  except
    on E: EArgumentNilException do WriteLn(E.Message);
  end;
end.
