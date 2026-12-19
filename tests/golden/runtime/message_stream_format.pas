program MessageStreamFormat;

// The bytes TMessageStream writes (greeting, data frames, end of messages), reading them
// back, the options, and the errors of the sending side that leave the stream usable.
uses
  System.SysUtils, System.Classes, Puy.IO.Messages;

function Hex(const Stream: TMemoryStream): string;
begin
  Result := '';
  var Bytes: TBytes;
  SetLength(Bytes, Stream.Size);
  var Saved := Stream.Position;
  Stream.Position := 0;
  Stream.ReadBuffer(Bytes, Length(Bytes));
  Stream.Position := Saved;
  for var I := 0 to Stream.Size - 1 do
  begin
    if I > 0 then
      Result := Result + ' ';
    Result := Result + IntToHex(Bytes[I], 2);
  end;
end;

type
  // Keeps its bytes after Close, so that the case can show what Close wrote.
  TKeptStream = class(TMemoryStream)
  public
    Name: string;
    procedure Close; override;
  end;

procedure TKeptStream.Close;
begin
  WriteLn(Name, ' closed');
end;

function Raw(const Values: array of Byte): TBytes;
begin
  SetLength(Result, Length(Values));
  for var I := 0 to High(Values) do
    Result[I] := Values[I];
end;

function Text(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

procedure ReadAll(const Data: TMemoryStream);
begin
  Data.Position := 0;
  var Conn: IMessageConnection := TMessageStream.Create(Data, TMemoryStream.Create);
  var Message: TBytes;
  while Conn.ReceiveMessage(Message) do
    WriteLn('message (', Length(Message), '): ', TEncoding.UTF8.GetString(Message));
  WriteLn('end: ', Conn.ReceiveMessage(Message), ' ', Length(Message));
end;

begin
  WriteLn('default MaxMessageSize: ', TMessageStreamOptions.Default.MaxMessageSize);

  // Creating does no I/O; the greeting goes out with the first frame.
  var Data := TMemoryStream.Create;
  var Conn: IMessageConnection := TMessageStream.Create(Data);
  WriteLn('after Create: ', Data.Size);
  Conn.SendMessage(Text('hi'));
  Conn.SendMessage(nil);
  Conn.CloseSend;
  WriteLn(Hex(Data));
  ReadAll(Data);

  // CloseSend alone writes the greeting and the end of messages.
  Data := TMemoryStream.Create;
  Conn := TMessageStream.Create(Data);
  Conn.CloseSend;
  WriteLn(Hex(Data));
  try
    Conn.SendMessage(Text('late'));
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Conn.CloseSend;
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // A message over this side's limit is refused before anything is written.
  var Options := TMessageStreamOptions.Default;
  Options.MaxMessageSize := 3;
  Data := TMemoryStream.Create;
  var Limited := TMessageStream.Create(Data, Options);
  WriteLn('MaxMessageSize: ', Limited.MaxMessageSize);
  try
    Limited.SendMessage(Text('four'));
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('after refusal: ', Data.Size);
  Limited.SendMessage(Text('abc'));
  WriteLn(Hex(Data));

  // Close sends the end of messages when it is not sent yet, then closes the stream.
  var Kept := TKeptStream.Create;
  Kept.Name := 'write stream';
  var Pending := TKeptStream.Create;
  Pending.Name := 'read stream';
  Conn := TMessageStream.Create(Pending, Kept);
  Conn.SendMessage(Text('bye'));
  Conn.Close;
  Conn.Close;
  WriteLn(Hex(Kept));
  var Message: TBytes;
  try
    Conn.ReceiveMessage(Message);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Conn.SendMessage(Text('x'));
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // A receive on a fresh connection sends this side's greeting first.
  var Incoming := TMemoryStream.Create;
  Incoming.WriteBuffer(Raw([$50, $55, $59, $4D, 0, 1, 0, 0, 1]), 9);
  Incoming.Position := 0;
  var Outgoing := TMemoryStream.Create;
  Conn := TMessageStream.Create(Incoming, Outgoing);
  var Received := Conn.ReceiveMessage(Message);
  WriteLn('received: ', Received, ' ', Length(Message), ', sent: ', Hex(Outgoing));

  // Bad arguments.
  Options.MaxMessageSize := 0;
  try
    TMessageStream.Create(TMemoryStream.Create, Options);
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  // A whole frame must fit in the read buffer: High(Integer) - 5 at most.
  Options.MaxMessageSize := High(Integer) - 5;
  WriteLn('largest MaxMessageSize: ', TMessageStream.Create(TMemoryStream.Create, Options).MaxMessageSize);
  Options.MaxMessageSize := High(Integer) - 4;
  try
    TMessageStream.Create(TMemoryStream.Create, Options);
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TMessageStream.Create(nil);
  except
    on E: EArgumentNilException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
