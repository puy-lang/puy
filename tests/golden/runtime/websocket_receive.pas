// puy-test: random=12345
program websocket_receive;

// A WebSocket reads messages from frames split at any byte: fragments are joined, the three
// length forms are read, pings are answered between fragments, and the peer's close frame is
// answered and ends the for-in loop.
uses System.SysUtils, System.Classes, System.Math, Puy.Net.WebSocket;

type
  // A peer in memory: reads return the given bytes (at most MaxRead at a time), and the
  // bytes written are kept.
  TPeerStream = class(TStream)
  public
    Input: TBytesStream;
    Output: TBytesStream;
    MaxRead: Integer;
    Closed: Boolean;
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

procedure Receive(const Title: string; const Input: TBytes; Client: Boolean; MaxRead: Integer);
begin
  WriteLn(Title, ' (reads of ', MaxRead, ')');
  var Stream := TPeerStream.Create(Input, MaxRead);
  var Ws: TWebSocket;
  if Client then
    Ws := TWebSocket.CreateClient(Stream)
  else
    Ws := TWebSocket.CreateServer(Stream);
  for var Msg in Ws do
  begin
    if Msg.IsText then
      WriteLn('  text ''', Msg.Text, '''')
    else
      WriteLn('  binary len=', Length(Msg.Data), ' [', Hex(Copy(Msg.Data, 0, 8)), ']');
    ShowWritten(Stream);
  end;
  WriteLn('  closed code=', Ws.CloseCode, ' reason=''', Ws.CloseReason, ''' state=', Ord(Ws.State), ' stream closed=', Stream.Closed);
  ShowWritten(Stream);
end;

begin
  var FromClient := Join([
    Frame($81, Utf8('héllo'), True),
    Frame($82, nil, True),
    Frame($82, Filled(126, 7), True),
    Frame($82, Filled(70000, 9), True),
    Frame($01, Utf8('frag'), True),
    Frame($89, Utf8('p'), True),
    Frame($00, nil, True),
    Frame($8A, nil, True),
    Frame($80, Utf8('ment'), True),
    Frame($88, [$03, $E8] + Utf8('bye'), True)
  ]);
  Receive('server', FromClient, False, MaxInt);
  Receive('server', FromClient, False, 1);
  Receive('server', FromClient, False, 5);

  // A server's frames are not masked; a 64-bit length that fits a shorter form is accepted.
  var FromServer := Join([
    [$82, 127, 0, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3],
    Frame($01, Utf8('a'), False),
    Frame($80, Utf8('b'), False),
    Frame($89, nil, False),
    Frame($88, nil, False)
  ]);
  Receive('client', FromServer, True, MaxInt);
  Receive('client', FromServer, True, 2);

  // A text message split inside a character is checked once it is whole.
  var Euro := Utf8('€');
  Receive('split character', Join([
    Frame($01, Copy(Euro, 0, 1), True),
    Frame($80, Copy(Euro, 1, 2), True),
    Frame($88, [$0F, $A0], True)
  ]), False, MaxInt);
end.
