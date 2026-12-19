// puy-test: random=12345
program websocket_send;

// A WebSocket writes each message as one frame (masked by a client) in the shortest length
// form, and Close sends the close frame and waits for the peer's, leaving the messages before
// it. Operations after the close frame raise EWebSocketClosed; bad arguments raise before any
// I/O.
uses System.SysUtils, System.Classes, System.Math, Puy.Net.Sockets, Puy.Net.WebSocket;

type
  // A peer in memory: reads return the given bytes (at most MaxRead at a time), and the
  // bytes written are kept.
  TPeerStream = class(TStream)
  public
    Input: TBytesStream;
    Output: TBytesStream;
    MaxRead: Integer;
    Closed: Boolean;
    FailWrites: Boolean;
    constructor Create(const Bytes: TBytes; AMaxRead: Integer = MaxInt);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

constructor TPeerStream.Create(const Bytes: TBytes; AMaxRead: Integer);
begin
  inherited Create;
  Input := TBytesStream.Create(Bytes);
  Output := TBytesStream.Create;
  MaxRead := AMaxRead;
end;

function TPeerStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Input.Read(Buffer, Offset, Min(Count, MaxRead));
end;

function TPeerStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FailWrites then
    raise ESocketError.Create('cannot write to socket: broken pipe');
  Result := Output.Write(Buffer, Offset, Count);
end;

function TPeerStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

procedure TPeerStream.Close;
begin
  Closed := True;
end;

function Join(const Parts: array of TBytes): TBytes;
begin
  Result := nil;
  for var Part in Parts do
    Result := Result + Part;
end;

function Utf8(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Filled(Count: Integer; Value: Byte): TBytes;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := Value;
end;

// A frame as a peer writes it: B0 is FIN, RSV and the opcode; a client's frame is masked
// with the key 37 FA 21 3D.
function Frame(B0: Byte; const Payload: TBytes; Masked: Boolean): TBytes;
const
  Key: array[0..3] of Byte = ($37, $FA, $21, $3D);
begin
  var Count := Length(Payload);
  var MaskBit := 0;
  if Masked then
    MaskBit := $80;
  Result := [B0];
  if Count <= 125 then
    Result := Result + [Byte(MaskBit or Count)]
  else if Count <= 65535 then
    Result := Result + [Byte(MaskBit or 126), Byte(Count shr 8), Byte(Count and $FF)]
  else
  begin
    Result := Result + [Byte(MaskBit or 127), 0, 0, 0, 0];
    Result := Result + [Byte(Count shr 24), Byte((Count shr 16) and $FF), Byte((Count shr 8) and $FF), Byte(Count and $FF)];
  end;
  var Body := Copy(Payload);
  if Masked then
  begin
    Result := Result + [Key[0], Key[1], Key[2], Key[3]];
    for var I := 0 to Count - 1 do
      Body[I] := Body[I] xor Key[I and 3];
  end;
  Result := Result + Body;
end;

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
  begin
    if Result <> '' then
      Result := Result + ' ';
    Result := Result + IntToHex(B, 2);
  end;
end;

// The frames written, one a line: the opcode, FIN, whether masked, and the payload unmasked
// (a close frame's code and reason, otherwise its length and up to 8 bytes in hex).
procedure ShowWritten(const Stream: TPeerStream);
begin
  var B := Copy(Stream.Output.Bytes, 0, Stream.Output.Size);
  var I := 0;
  while I < Length(B) do
  begin
    var Fin := B[I] and $80 <> 0;
    var Op := B[I] and $0F;
    var Masked := B[I + 1] and $80 <> 0;
    var Count: Int64 := B[I + 1] and $7F;
    I := I + 2;
    if Count = 126 then
    begin
      Count := B[I] shl 8 or B[I + 1];
      I := I + 2;
    end
    else if Count = 127 then
    begin
      Count := 0;
      for var J := 0 to 7 do
        Count := Count shl 8 or B[I + J];
      I := I + 8;
    end;
    var Key: TBytes := [0, 0, 0, 0];
    if Masked then
    begin
      Key := Copy(B, I, 4);
      I := I + 4;
    end;
    var Payload := Copy(B, I, Count);
    for var J := 0 to Length(Payload) - 1 do
      Payload[J] := Payload[J] xor Key[J and 3];
    I := I + Count;
    Write('  wrote op=', Op, ' fin=', Fin, ' masked=', Masked);
    if Op = 8 then
    begin
      if Count >= 2 then
        Write(' code=', Payload[0] shl 8 or Payload[1], ' reason=''', TEncoding.UTF8.GetString(Payload, 2, Count - 2), '''');
    end
    else
      Write(' len=', Count, ' [', Hex(Copy(Payload, 0, 8)), ']');
    WriteLn;
  end;
  Stream.Output.Clear;
end;

procedure Sends(Client: Boolean);
begin
  WriteLn('client=', Client);
  var Stream := TPeerStream.Create(nil);
  var Ws: TWebSocket;
  if Client then
    Ws := TWebSocket.CreateClient(Stream)
  else
    Ws := TWebSocket.CreateServer(Stream);
  Ws.SendText('héllo');
  Ws.SendText('');
  Ws.SendBinary(Filled(125, 1));
  Ws.SendBinary(Filled(126, 2));
  Ws.SendBinary(Filled(65535, 3));
  Ws.SendBinary(Filled(65536, 4));
  Ws.Ping;
  Ws.Ping(Filled(125, 5));
  Ws.Close(4001, 'done ✓');
  ShowWritten(Stream);
  WriteLn('  state=', Ord(Ws.State), ' code=', Ws.CloseCode);
end;

procedure Closing;
begin
  WriteLn('close waits for the peer');
  var Stream := TPeerStream.Create(Join([
    Frame($81, Utf8('left'), True),
    Frame($89, Utf8('p'), True),
    Frame($88, [$03, $E9] + Utf8('away'), True)
  ]));
  var Ws := TWebSocket.CreateServer(Stream);
  Ws.Close;
  ShowWritten(Stream);
  WriteLn('  state=', Ord(Ws.State), ' code=', Ws.CloseCode, ' reason=', Ws.CloseReason, ' stream closed=', Stream.Closed);
  Ws.Close(1001);
  ShowWritten(Stream);
  try
    Ws.SendText('late');
  except
    on E: EWebSocketClosed do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' ', E.CloseCode, ' ', E.CloseReason);
  end;
  try
    Ws.Receive;
  except
    on E: EWebSocketClosed do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' ', E.CloseCode, ' ', E.CloseReason);
  end;
  for var Msg in Ws do
    WriteLn('  unexpected message');

  WriteLn('close when the peer ends the stream');
  Stream := TPeerStream.Create(nil);
  Ws := TWebSocket.CreateClient(Stream);
  Ws.Close(1000);
  WriteLn('  state=', Ord(Ws.State), ' code=', Ws.CloseCode, ' stream closed=', Stream.Closed);

  WriteLn('close from the peer without a code');
  Stream := TPeerStream.Create(Frame($88, nil, True));
  Ws := TWebSocket.CreateServer(Stream);
  try
    Ws.Receive;
  except
    on E: EWebSocketClosed do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' ', E.CloseCode);
  end;
  ShowWritten(Stream);
  try
    Ws.Ping;
  except
    on E: EWebSocketClosed do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;

  WriteLn('the peer''s code is kept when the answer cannot be written');
  Stream := TPeerStream.Create(Frame($88, [$03, $E8] + Utf8('bye'), True));
  Stream.FailWrites := True;
  Ws := TWebSocket.CreateServer(Stream);
  try
    Ws.Receive;
  except
    on E: EWebSocketClosed do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' ', E.CloseCode, ' ', E.CloseReason);
  end;
  WriteLn('  state=', Ord(Ws.State), ' code=', Ws.CloseCode, ' reason=', Ws.CloseReason, ' stream closed=', Stream.Closed);

  WriteLn('a stream not owned stays open');
  Stream := TPeerStream.Create(Frame($88, [$03, $E8], True));
  Ws := TWebSocket.CreateServer(Stream, False);
  Ws.Close;
  WriteLn('  state=', Ord(Ws.State), ' stream closed=', Stream.Closed);

  WriteLn('the last reference closes the stream without a close frame');
  Stream := TPeerStream.Create(nil);
  Ws := TWebSocket.CreateServer(Stream);
  Ws := nil;
  WriteLn('  stream closed=', Stream.Closed, ' written=', Stream.Output.Size);
end;

procedure Arguments;
begin
  WriteLn('arguments');
  var Ws := TWebSocket.CreateServer(TPeerStream.Create(nil));
  var Codes: TArray<Word> := [0, 999, 1004, 1005, 1006, 1015, 1016, 2999, 5000, 65535];
  for var Code in Codes do
    try
      Ws.Close(Code);
    except
      on E: Exception do
        WriteLn('  ', E.ClassName, ': ', E.Message);
    end;
  try
    Ws.Close(1000, StringOfChar('a', 124));
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    Ws.Close(1000, StringOfChar('é', 62));
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    Ws.Ping(Filled(126, 0));
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('  state=', Ord(Ws.State));
  var Options := TWebSocketOptions.Default;
  WriteLn('  default MaxMessageSize=', Options.MaxMessageSize);
  Options.MaxMessageSize := 124;
  try
    TWebSocket.CreateClient(TPeerStream.Create(nil), Options);
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    TWebSocket.CreateServer(nil);
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  var Msg := Default(TWebSocketMessage);
  Msg.MessageType := TWebSocketMessageType.Binary;
  try
    WriteLn(Msg.Text);
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Sends(False);
  Sends(True);
  Closing;
  Arguments;
end.
