program HttpFuzzDriver;

// Run the parser with bounded limits and reads split at arbitrary byte boundaries.
uses
  System.Classes, System.Math, System.SysUtils, Puy.Console, Puy.Net.Http;

type
  TShortStream = class(TBytesStream)
  public
    MaxRead: Integer;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TShortStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := inherited Read(Buffer, Offset, Min(Count, MaxRead));
end;

procedure Drain(const Body: TStream; var Buffer: TBytes);
begin
  while Body.Read(Buffer, Length(Buffer)) > 0 do
  begin
  end;
end;

procedure Run;
begin
  var Input := TConsole.Input;
  var Mode: Byte := 0;
  if Input.ReadData(Mode) = 0 then
    Exit;
  var Stream := TShortStream.Create;
  Stream.MaxRead := (Mode div 3) mod 16 + 1;
  var Buffer: TBytes;
  SetLength(Buffer, 512);
  var N := Input.Read(Buffer, Length(Buffer));
  while N > 0 do
  begin
    Stream.WriteBuffer(Buffer, N);
    N := Input.Read(Buffer, Length(Buffer));
  end;
  Stream.Position := 0;
  var Limits := THttpLimits.ServerDefault;
  Limits.MaxStartLine := 256;
  Limits.MaxHeaderLine := 256;
  Limits.MaxHeaderBytes := 2048;
  Limits.MaxHeaderCount := 16;
  Limits.MaxChunkLine := 64;
  Limits.MaxBodySize := 4096;
  var Reader := THttpReader.Create(Stream, Limits);
  if Mode mod 3 = 0 then
  begin
    var Head := Reader.ReadRequestHead;
    while Head <> nil do
    begin
      Drain(Reader.OpenRequestBody(Head), Buffer);
      if not Head.KeepAlive then
        Break;
      Head := Reader.ReadRequestHead;
    end;
  end
  else
  begin
    var Method := 'GET';
    if Mode mod 3 = 2 then
      Method := 'HEAD';
    var Head := Reader.ReadResponseHead;
    while Head <> nil do
    begin
      Drain(Reader.OpenResponseBody(Head, Method), Buffer);
      Head := Reader.ReadResponseHead;
    end;
  end;
end;

begin
  try
    Run;
    WriteLn('ok');
  except
    on E: EHttpProtocolError do
      WriteLn('rejected ', E.StatusCode);
  end;
end.
