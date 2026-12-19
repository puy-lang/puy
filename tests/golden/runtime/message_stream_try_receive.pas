program MessageStreamTryReceive;

// TMessageStream.TryReceiveMessage (IBufferedMessageConnection) hands out a message only when
// its buffer holds the whole frame (and the greeting before it): no I/O, no wait. A frame cut
// by the chunks the stream returns waits for the next ReceiveMessage; buffered bytes that
// cannot be a frame raise as ReceiveMessage does; a task waiting to receive makes it False.
uses
  System.SysUtils, System.Classes, Puy.IO.Messages, Puy.Tasks;

type
  // Returns at most Chunk bytes from each read and lets other tasks run first. Keeps its bytes
  // after Close, so that the connection that wrote them can go.
  TChunkStream = class(TMemoryStream)
  public
    Chunk: Integer;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure Close; override;
  end;

procedure TChunkStream.Close;
begin
end;

function TChunkStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  TTask.Yield;
  if Count > Chunk then
    Count := Chunk;
  Result := inherited Read(Buffer, Offset, Count);
end;

function Text(const Data: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Data);
end;

// The bytes of a message stream that sends the given messages and then the end.
function Written(const Messages: array of string): TChunkStream;
begin
  Result := TChunkStream.Create;
  Result.Chunk := MaxInt;
  var Conn: IMessageConnection := TMessageStream.Create(TMemoryStream.Create, Result);
  for var M in Messages do
    Conn.SendMessage(TEncoding.UTF8.GetBytes(M));
  Conn.CloseSend;
  Result.Position := 0;
end;

function Raw(const Values: array of Byte): TChunkStream;
begin
  Result := TChunkStream.Create;
  Result.Chunk := MaxInt;
  var Bytes: TBytes;
  SetLength(Bytes, Length(Values));
  for var I := 0 to High(Values) do
    Bytes[I] := Values[I];
  Result.WriteBuffer(Bytes, Length(Bytes));
  Result.Position := 0;
end;

begin
  var Message: TBytes;

  // Everything arrives in one read: after the first message the rest is buffered.
  var Conn: IBufferedMessageConnection :=
      TMessageStream.Create(Written(['one', 'two', 'three']), TMemoryStream.Create);
  WriteLn('before reading: ', Conn.TryReceiveMessage(Message));
  WriteLn(Conn.ReceiveMessage(Message), ' ', Text(Message));
  while Conn.TryReceiveMessage(Message) do
    WriteLn('buffered: ', Text(Message));
  WriteLn('after the end: ', Conn.TryReceiveMessage(Message), ' ', Length(Message));
  WriteLn('receive after the end: ', Conn.ReceiveMessage(Message));

  // Reads of 9 bytes cut the frames: a whole frame left in the buffer is taken without waiting,
  // a cut one waits for the next ReceiveMessage.
  var Chunked := Written(['abcdef', 'gh', 'ijklmnop']);
  Chunked.Chunk := 9;
  Conn := TMessageStream.Create(Chunked, TMemoryStream.Create);
  var Received: TArray<string> := nil;
  while True do
  begin
    if Conn.TryReceiveMessage(Message) then
      Received := Received + ['try ' + Text(Message)]
    else if Conn.ReceiveMessage(Message) then
      Received := Received + ['receive ' + Text(Message)]
    else
      Break;
  end;
  WriteLn(string.Join(', ', Received));

  // A greeting cut by the read is not received from either.
  var Greeting := Written(['x']);
  Greeting.Chunk := 3;
  Conn := TMessageStream.Create(Greeting, TMemoryStream.Create);
  WriteLn(Conn.ReceiveMessage(Message), ' ', Text(Message), ' ', Conn.TryReceiveMessage(Message));

  // Buffered bytes that cannot be a frame raise and break the receiving side.
  Conn := TMessageStream.Create(
    Raw([$50, $55, $59, $4D, 0, 1, 0, 0, 0, 0, 0, 0, 1, $41, 7]), TMemoryStream.Create
  );
  WriteLn(Conn.ReceiveMessage(Message), ' ', Text(Message));
  try
    Conn.TryReceiveMessage(Message);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Conn.TryReceiveMessage(Message);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // While another task waits in ReceiveMessage, TryReceiveMessage does not take its message.
  var Slow := Written(['first', 'second']);
  Slow.Chunk := 1;
  Conn := TMessageStream.Create(Slow, TMemoryStream.Create);
  var Shared := Conn;
  var Waiting := TTask.Future<string>(
    function: string
    begin
      var Data: TBytes;
      Shared.ReceiveMessage(Data);
      Result := Text(Data);
    end);
  TTask.Yield;
  WriteLn('while another task receives: ', Conn.TryReceiveMessage(Message));
  WriteLn('the other task: ', Waiting.Value);
  WriteLn(Conn.ReceiveMessage(Message), ' ', Text(Message));
end.
