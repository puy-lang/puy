program WebSocketFuzzDriver;

// Receives frames as a server or a client, with a small message limit and reads split at
// arbitrary byte boundaries, and echoes each message. The first byte of the input chooses the
// side (bit 0: client) and the most bytes a read returns; the rest is what the peer sent.
uses
  System.Classes, System.Math, System.SysUtils, Puy.Console, Puy.Net.WebSocket;

type
  TPeerStream = class(TStream)
  public
    Input: TBytesStream;
    MaxRead: Integer;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

function TPeerStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Input.Read(Buffer, Offset, Min(Count, MaxRead));
end;

function TPeerStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Count;
end;

function TPeerStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

procedure Run;
begin
  var Console := TConsole.Input;
  var Mode: Byte := 0;
  if Console.ReadData(Mode) = 0 then
    Exit;
  var Stream := TPeerStream.Create;
  Stream.Input := TBytesStream.Create;
  Stream.MaxRead := (Mode shr 1) mod 16 + 1;
  var Buffer: TBytes;
  SetLength(Buffer, 512);
  var N := Console.Read(Buffer, Length(Buffer));
  while N > 0 do
  begin
    Stream.Input.WriteBuffer(Buffer, N);
    N := Console.Read(Buffer, Length(Buffer));
  end;
  Stream.Input.Position := 0;
  var Options := TWebSocketOptions.Default;
  Options.MaxMessageSize := 1024;
  var Ws: TWebSocket;
  if Mode and 1 <> 0 then
    Ws := TWebSocket.CreateClient(Stream, Options)
  else
    Ws := TWebSocket.CreateServer(Stream, Options);
  for var Msg in Ws do
    if Msg.IsText then
      Ws.SendText(Msg.Text)
    else
      Ws.SendBinary(Msg.Data);
end;

begin
  try
    Run;
    WriteLn('ok');
  except
    on E: EWebSocketError do
      WriteLn('rejected ', E.CloseCode);
  end;
end.
