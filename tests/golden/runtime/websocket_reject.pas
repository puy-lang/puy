// puy-test: random=12345
program websocket_reject;

// Frames RFC 6455 5 does not allow, and messages over the limit, raise EWebSocketError after
// the close frame with its code is sent; a stream that ends inside a frame is 1006, with no
// close frame.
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

procedure Check(const Title: string; const Input: TBytes; Client: Boolean = False);
begin
  Write(Title, ': ');
  var Stream := TPeerStream.Create(Input);
  var Options := TWebSocketOptions.Default;
  Options.MaxMessageSize := 200;
  var Ws: TWebSocket;
  if Client then
    Ws := TWebSocket.CreateClient(Stream, Options)
  else
    Ws := TWebSocket.CreateServer(Stream, Options);
  try
    for var Msg in Ws do
      Write('message len=', Length(Msg.Data), ', ');
    WriteLn('closed ', Ws.CloseCode);
  except
    on E: EWebSocketError do
      WriteLn(E.ClassName, ' ', E.CloseCode, ' ', E.Message, ' (CloseCode ', Ws.CloseCode, ', state ', Ord(Ws.State), ')');
  end;
  ShowWritten(Stream);
end;

begin
  var Close := Frame($88, [$03, $E8], True);
  Check('reserved bit 1', Join([Frame($C1, Utf8('x'), True), Close]));
  Check('reserved bit 3', Join([Frame($91, Utf8('x'), True), Close]));
  Check('opcode 3', Join([Frame($83, nil, True), Close]));
  Check('opcode 11', Join([Frame($8B, nil, True), Close]));
  Check('unmasked to the server', Join([Frame($81, Utf8('x'), False), Close]));
  Check('masked to the client', Join([Frame($81, Utf8('x'), True)]), True);
  Check('fragmented ping', Join([Frame($09, nil, True), Close]));
  Check('long ping', Join([Frame($89, Filled(126, 0), True), Close]));
  Check('continuation first', Join([Frame($80, Utf8('x'), True), Close]));
  Check('new message inside one', Join([Frame($01, Utf8('x'), True), Frame($81, Utf8('y'), True), Close]));
  Check('length bit 63', [$82, $FF, $80, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
  Check('invalid UTF-8', Join([Frame($81, [$C3, $28], True), Close]));
  Check('surrogate in UTF-8', Join([Frame($81, [$ED, $A0, $80], True), Close]));
  Check('truncated UTF-8 at the end', Join([Frame($01, Utf8('a'), True), Frame($80, [$E2, $82], True), Close]));
  // A fragment with invalid UTF-8 fails at once, before the rest of the message (none comes
  // here); only a character cut at the end of a fragment waits for the next one.
  Check('invalid UTF-8 in the first fragment', Frame($01, [$61, $C3, $28], True));
  Check('invalid UTF-8 in a middle fragment', Join([Frame($01, Utf8('a'), True), Frame($00, [$E2, $28], True)]));
  Check('start above U+10FFFF in a fragment', Frame($01, [$61, $F4, $90], True));
  Check('start of a surrogate in a fragment', Join([Frame($01, Utf8('a'), True), Frame($00, [$ED, $A0], True)]));
  Check('character cut over three fragments', Join([Frame($01, [$F0, $9F], True), Frame($00, [$98], True), Frame($80, [$80], True), Close]));
  Check('truncated UTF-8 in one frame', Join([Frame($81, [$E2, $82], True), Close]));
  Check('binary is not checked', Join([Frame($82, [$C3, $28], True), Close]));
  Check('1-byte close', Join([Frame($88, [$03], True)]));
  Check('close code 999', Join([Frame($88, [$03, $E7], True)]));
  Check('close code 1004', Join([Frame($88, [$03, $EC], True)]));
  Check('close code 1005', Join([Frame($88, [$03, $ED], True)]));
  Check('close code 1006', Join([Frame($88, [$03, $EE], True)]));
  Check('close code 1015', Join([Frame($88, [$03, $F7], True)]));
  Check('close code 2999', Join([Frame($88, [$0B, $B7], True)]));
  Check('close code 5000', Join([Frame($88, [$13, $88], True)]));
  Check('close code 1014', Join([Frame($88, [$03, $F6], True)]));
  Check('close code 4999', Join([Frame($88, [$13, $87], True)]));
  Check('close reason not UTF-8', Join([Frame($88, [$03, $E8, $FF], True)]));
  Check('200 bytes', Join([Frame($82, Filled(200, 1), True), Close]));
  Check('201 bytes', Join([Frame($82, Filled(201, 1), True), Close]));
  Check('201 bytes in fragments', Join([Frame($02, Filled(100, 1), True), Frame($80, Filled(101, 1), True), Close]));
  Check('huge length', [$82, $FF, $00, 0, 0, 0, $FF, 0, 0, 0, 1, 2, 3, 4]);
  Check('end in the header', [$81]);
  Check('end in the payload', Copy(Frame($81, Utf8('hello'), True), 0, 8));
  Check('end in a message', Frame($01, Utf8('x'), True));
  Check('end before the close frame', Frame($81, Utf8('x'), True));
end.
