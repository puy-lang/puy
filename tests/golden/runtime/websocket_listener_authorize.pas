// puy-test: clock=0, random=12345
program websocket_listener_authorize;

// TWebSocketListener calls Authorize after the shape and the Origin of the handshake: the
// request it sees, the identity read back from the socket, the 401 of a refusal, the 500 and the
// exception of a failing Authorize, a canceled Authorize that ends the connection without an
// answer, the earlier refusals that do not call it, and a target CreateFromHead refuses.
uses
  System.SysUtils, System.Classes, System.Math, Puy.IO, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Net.Sockets, Puy.Net.WebSocket, Puy.Tasks, Puy.Isolates;

type
  // One end of a connection in memory: the chunks it writes go to the peer through a channel.
  TMemEnd = class(TIOStream)
  public
    Incoming: TChannel<TBytes>;
    Outgoing: TChannel<TBytes>;
    Pending: TBytes;
    constructor Create;
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
  end;

  // A listener whose connections come from TMemDialer.
  TMemListener = class(TRefObject, IStreamListener)
  public
    Queue: TChannel<TIOStream>;
    Name: string;
    constructor Create(const AName: string);
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
  end;

  // A dialer that makes a connection in memory and hands its other end to a TMemListener.
  TMemDialer = class(TRefObject, IStreamDialer)
  public
    Listener: TMemListener;
    constructor Create(const AListener: TMemListener);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;

constructor TMemEnd.Create;
begin
  inherited Create;
end;

function TMemEnd.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Length(Pending) = 0 then
    try
      Pending := Incoming.Receive;
    except
      on E: EChannelClosed do
        Exit(0);
    end;
  Result := Min(Count, Length(Pending));
  for var I := 0 to Result - 1 do
    Buffer[Offset + I] := Pending[I];
  Pending := Copy(Pending, Result, Length(Pending) - Result);
end;

function TMemEnd.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  try
    Outgoing.Send(Copy(Buffer, Offset, Count));
  except
    on E: EChannelClosed do
      raise ESocketError.Create('cannot write to socket: broken pipe');
  end;
  Result := Count;
end;

procedure TMemEnd.CloseCore;
begin
  Outgoing.Close;
  Incoming.Close;
end;

procedure Pair(out A, B: TMemEnd);
begin
  var AtoB := TChannel<TBytes>.Create(100);
  var BtoA := TChannel<TBytes>.Create(100);
  A := TMemEnd.Create;
  A.Incoming := BtoA;
  A.Outgoing := AtoB;
  B := TMemEnd.Create;
  B.Incoming := AtoB;
  B.Outgoing := BtoA;
end;

constructor TMemListener.Create(const AName: string);
begin
  inherited Create;
  Queue := TChannel<TIOStream>.Create(10);
  Name := AName;
end;

function TMemListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := Queue.Receive;
end;

procedure TMemListener.Close;
begin
  Queue.Close;
end;

function TMemListener.Address: string;
begin
  Result := Name;
end;

constructor TMemDialer.Create(const AListener: TMemListener);
begin
  inherited Create;
  Listener := AListener;
end;

function TMemDialer.Dial(Timeout: Integer): TIOStream;
begin
  var A: TMemEnd;
  var B: TMemEnd;
  Pair(A, B);
  Listener.Queue.Send(A);
  Result := B;
end;

function TMemDialer.Address: string;
begin
  Result := 'mem';
end;

procedure Show(E: Exception);
begin
  var Text := E.ClassName + ': ' + E.Message;
  if E is EWebSocketHandshakeError then
    Text := Text + ' (status ' + IntToStr(EWebSocketHandshakeError(E).StatusCode) + ')'
  else if E is EWebSocketError then
    Text := Text + ' (code ' + IntToStr(EWebSocketError(E).CloseCode) + ')';
  WriteLn(Text);
end;


function ReadText(Stream: TStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

procedure WriteText(Stream: TStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

function NoPing: TWebSocketOptions;
begin
  Result := TWebSocketOptions.Default;
  Result.PingInterval := 0;
end;

var
  Calls: Integer;

// Lets in a request with the bearer token `good`, as the identity `alice`; fails on `boom`, is
// canceled on `cancel`.
function Authorize(const Request: THttpServerRequest; var Identity: string): Boolean;
begin
  Inc(Calls);
  WriteLn('  Authorize: ', Request.Method, ' ', Request.Path, ' room=', Request.QueryParam('room'),
    ' bearer=', Request.BearerToken, ' sid=', Request.Cookie('sid'), ' tls=', Request.IsTls,
    ' id=[', Request.Id, '] body=[', Request.ContentAsString, ']');
  var Token := Request.BearerToken;
  if Token = 'boom' then
    raise EInvalidOperation.Create('the store of sessions is down');
  if Token = 'cancel' then
    raise ECanceledError.Create('the task was canceled');
  Identity := 'alice';
  Result := Token = 'good';
  if not Result then
    Identity := 'not kept';
end;

const
  Head = 'Host: mem'#13#10'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10 +
    'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=='#13#10'Sec-WebSocket-Version: 13'#13#10;

// Sends Request on a raw connection to Listener and prints what the server's first Read raises,
// how many times Authorize was called, the answer, and that the stream is broken.
procedure Refused(const Listener: IStreamListener; const Mem: TMemListener; const Request: string);
begin
  Calls := 0;
  var Raw := TMemDialer.Create(Mem).Dial;
  var Stream := Listener.AcceptStream;
  WriteText(Raw, Request);
  var Buffer: TBytes;
  SetLength(Buffer, 1);
  try
    Stream.Read(Buffer, 0, 1);
  except
    on E: Exception do
      Show(E);
  end;
  WriteLn('  calls: ', Calls);
  var Reader := THttpReader.Create(Raw, THttpLimits.ClientDefault);
  var Answer := Reader.ReadResponseHead;
  if Answer = nil then
    WriteLn('  no answer')
  else
  begin
    var Body := Reader.OpenResponseBody(Answer, 'GET');
    var Text := '';
    var N := Body.Read(Buffer, 0, 1);
    while N > 0 do
    begin
      Text := Text + TEncoding.UTF8.GetString(Buffer, 0, N);
      N := Body.Read(Buffer, 0, 1);
    end;
    WriteLn('  answer ', Answer.StatusCode, ' ', Text, ' (', Answer.Headers.Value('Content-Type'), ')');
  end;
  try
    Stream.Write(Buffer, 0, 1);
  except
    on E: Exception do
      Show(E);
  end;
end;

begin
  var Mem := TMemListener.Create('tcp://mem:80');
  var Options := TWebSocketAcceptOptions.Default;
  Options.WebSocket := NoPing;
  Options.Authorize := Authorize;
  var Listener: IStreamListener := TWebSocketListener.Create(Mem, '/chat', Options);

  WriteLn('-- let in: the identity of the socket');
  var Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream;
      Result := ReadText(Stream, 2) + ' from ' + TWebSocketStream(Stream).Socket.Identity;
      Stream.Close;
    end);
  var Client := TWebSocketClientOptions.Default;
  Client.WebSocket := NoPing;
  Client.Headers := THttpHeaders.Create;
  Client.Headers.Add('Authorization', 'Bearer good');
  Client.Headers.Add('Cookie', 'theme=dark; sid=s1');
  var Stream := TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://mem/chat?room=7', Client).Dial;
  WriteLn('client identity: [', TWebSocketStream(Stream).Socket.Identity, ']');
  WriteText(Stream, 'hi');
  WriteLn(Server.Value);
  Stream.Close;

  WriteLn('-- refused by Authorize: 401');
  Refused(Listener, Mem, 'GET /chat HTTP/1.1'#13#10 + Head + 'Authorization: Bearer bad'#13#10#13#10);
  Refused(Listener, Mem, 'GET /chat HTTP/1.1'#13#10 + Head + #13#10);

  WriteLn('-- Authorize fails: 500 and its exception');
  Refused(Listener, Mem, 'GET /chat HTTP/1.1'#13#10 + Head + 'Authorization: Bearer boom'#13#10#13#10);

  WriteLn('-- Authorize canceled: no answer');
  Refused(Listener, Mem, 'GET /chat HTTP/1.1'#13#10 + Head + 'Authorization: Bearer cancel'#13#10#13#10);

  WriteLn('-- refused before Authorize');
  Refused(Listener, Mem, 'GET /other HTTP/1.1'#13#10 + Head + 'Authorization: Bearer good'#13#10#13#10);
  Refused(Listener, Mem, 'POST /chat HTTP/1.1'#13#10 + Head + 'Authorization: Bearer good'#13#10#13#10);
  Refused(Listener, Mem, 'GET /chat HTTP/1.1'#13#10 + Head + 'Origin: https://evil.test'#13#10 +
    'Authorization: Bearer good'#13#10#13#10);

  WriteLn('-- a path the server rules cannot decode: 400 and EHttpProtocolError');
  var Undecodable: IStreamListener := TWebSocketListener.Create(Mem, '/a%zz', Options);
  Refused(Undecodable, Mem, 'GET /a%zz HTTP/1.1'#13#10 + Head + 'Authorization: Bearer good'#13#10#13#10);
end.
