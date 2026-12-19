// puy-test: clock=0, random=12345
program websocket_stream;

// TWebSocketStream shows a WebSocket as a TIOStream (binary messages carry the bytes, a write
// larger than MaxMessageSize goes as several messages, a text message is refused with 1003, the
// closing handshake ends the bytes), TWebSocketDialer and TWebSocketListener make the opening
// handshakes over dialers and listeners in memory (the server's handshake waits for the first
// Read or Write, and its refusals), and the checks of their arguments.
uses
  System.SysUtils, System.Classes, System.Math, Puy.IO, Puy.IO.Channels, Puy.IO.Messages,
  Puy.Net.Http, Puy.Net.Sockets, Puy.Net.WebSocket, Puy.Tasks, Puy.Isolates;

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

function ClientOptions: TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.WebSocket := NoPing;
end;

function AcceptOptions: TWebSocketAcceptOptions;
begin
  Result := TWebSocketAcceptOptions.Default;
  Result.WebSocket := NoPing;
end;

// Two ends of a WebSocket over a connection in memory, without the opening handshake.
procedure SocketPair(out Server, Client: TWebSocket; MaxMessageSize: Integer = 1048576);
begin
  var A: TMemEnd;
  var B: TMemEnd;
  Pair(A, B);
  var Options := NoPing;
  Options.MaxMessageSize := MaxMessageSize;
  Server := TWebSocket.CreateServer(A, Options);
  Client := TWebSocket.CreateClient(B, Options);
end;

procedure StreamBytes;
begin
  WriteLn('-- the bytes of binary messages, without their boundaries');
  var S: TWebSocket;
  var C: TWebSocket;
  SocketPair(S, C, 125);
  var Server := TWebSocketStream.Create(S);
  var Client: TIOStream := TWebSocketStream.Create(C);
  WriteLn('Socket: ', Server.Socket = S);
  C.SendBinary(TEncoding.UTF8.GetBytes('abc'));
  C.SendBinary(nil);
  C.SendBinary(TEncoding.UTF8.GetBytes('defg'));
  WriteLn(ReadText(Server, 5), ' ', ReadText(Server, 2));
  // 300 bytes go as messages of at most 125 bytes (MaxMessageSize)
  var Big: TBytes;
  SetLength(Big, 300);
  for var I := 0 to 299 do
    Big[I] := Ord('a') + I mod 26;
  Client.WriteBuffer(Big, 300);
  for var I := 1 to 3 do
    WriteLn('message of ', Length(S.Receive.Data), ' bytes');
  WriteText(Client, 'over');
  WriteLn(ReadText(Server, 4));
  // The peer's closing handshake ends the bytes
  C.SendBinary(TEncoding.UTF8.GetBytes('end'));
  var Closer := TTask.Future(
    procedure
    begin
      C.Close(1000, 'bye');
    end);
  WriteLn(ReadText(Server, 3));
  var Buffer: TBytes;
  SetLength(Buffer, 10);
  WriteLn('Read at the end: ', Server.Read(Buffer, 0, 10), ', again: ', Server.Read(Buffer, 0, 10));
  Closer.Wait;
  WriteLn('server CloseCode ', S.CloseCode, ' ', S.CloseReason);
  Server.Close;
  Client.Close;
end;

procedure StreamClose;
begin
  WriteLn('-- Close of the stream is the closing handshake with 1000');
  var S: TWebSocket;
  var C: TWebSocket;
  SocketPair(S, C);
  var Client := TWebSocketStream.Create(C);
  var Peer := TTask.Future(
    procedure
    begin
      try
        S.Receive;
      except
        on E: EWebSocketClosed do
          Show(E);
      end;
    end);
  Client.Close;
  Peer.Wait;
  WriteLn('client CloseCode ', C.CloseCode);
  var Buffer: TBytes;
  SetLength(Buffer, 1);
  try
    Client.Read(Buffer, 0, 1);
  except
    on E: Exception do
      Show(E);
  end;
end;

procedure StreamText;
begin
  WriteLn('-- a text message is refused with 1003');
  var S: TWebSocket;
  var C: TWebSocket;
  SocketPair(S, C);
  var Server := TWebSocketStream.Create(S);
  C.SendText('hello');
  var Buffer: TBytes;
  SetLength(Buffer, 5);
  try
    Server.Read(Buffer, 0, 5);
  except
    on E: EStreamError do
      Show(E);
  end;
  try
    C.Receive;
  except
    on E: EWebSocketError do
      Show(E);
  end;
end;

procedure Handshakes;
begin
  WriteLn('-- the dialer and the listener make the opening handshakes');
  var Mem := TMemListener.Create('tcp://mem:80');
  var Options := AcceptOptions;
  Options.Subprotocols := ['v2'];
  var Listener: IStreamListener := TWebSocketListener.Create(Mem, '/chat', Options);
  WriteLn('listener: ', Listener.Address);
  var Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream;
      WriteLn('accepted: ', Stream.ClassName, ', socket before the handshake: ',
        TWebSocketStream(Stream).Socket = nil);
      Result := ReadText(Stream, 4);
      WriteLn('server subprotocol: ', TWebSocketStream(Stream).Socket.Subprotocol);
      WriteText(Stream, 'pong');
      Stream.Close;
    end);
  var Client := ClientOptions;
  Client.Subprotocols := ['chat', 'v2'];
  var Dialer: IStreamDialer := TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://mem/chat?room=1', Client);
  WriteLn('dialer: ', Dialer.Address);
  var Stream := Dialer.Dial(5000);
  WriteLn('dialed: ', Stream.ClassName, ', subprotocol ', TWebSocketStream(Stream).Socket.Subprotocol);
  WriteText(Stream, 'ping');
  WriteLn(ReadText(Stream, 4), ' ', Server.Value);
  var Buffer: TBytes;
  SetLength(Buffer, 1);
  WriteLn('after the server closed: ', Stream.Read(Buffer, 0, 1));
  Stream.Close;
end;

// Sends Request on a raw connection to Listener and prints the answer's status line and what
// the server's first Read raises.
procedure Refused(const Listener: IStreamListener; const Mem: TMemListener; const Request: string);
begin
  var Raw := TMemDialer.Create(Mem).Dial;
  var Stream := Listener.AcceptStream;
  if Request <> '' then
    WriteText(Raw, Request)
  else
    Raw.Close;
  var Buffer: TBytes;
  SetLength(Buffer, 1);
  try
    Stream.Read(Buffer, 0, 1);
  except
    on E: Exception do
      Show(E);
  end;
  if Request <> '' then
  begin
    var Answer := THttpReader.Create(Raw, THttpLimits.ClientDefault).ReadResponseHead;
    var Line := '  answer ' + IntToStr(Answer.StatusCode);
    if Answer.Headers.Contains('Sec-WebSocket-Version') then
      Line := Line + ' Sec-WebSocket-Version: ' + Answer.Headers.Value('Sec-WebSocket-Version');
    WriteLn(Line);
  end;
  // The stream is broken after a failed handshake
  try
    Stream.Write(Buffer, 0, 1);
  except
    on E: Exception do
      Show(E);
  end;
end;

procedure Refusals;
begin
  WriteLn('-- the listener refuses a request that is not a handshake for its path');
  var Mem := TMemListener.Create('unix:/run/app.sock');
  var Listener: IStreamListener := TWebSocketListener.Create(Mem, '/ws', AcceptOptions);
  WriteLn('listener: ', Listener.Address);
  const Head = 'Host: mem'#13#10'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10 +
    'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=='#13#10;
  Refused(Listener, Mem, 'GET /other HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 13'#13#10#13#10);
  Refused(Listener, Mem, 'POST /ws HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 13'#13#10#13#10);
  Refused(Listener, Mem, 'GET /ws HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 8'#13#10#13#10);
  Refused(Listener, Mem, 'GET /ws HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 13'#13#10 +
    'Content-Length: 2'#13#10#13#10'ab');
  Refused(Listener, Mem, 'GET /ws HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 13'#13#10 +
    'Origin: https://evil.test'#13#10#13#10);
  Refused(Listener, Mem, 'GET /ws HTTP/1.1 nonsense'#13#10#13#10);
  Refused(Listener, Mem, '');

  // An empty body is read past, and the query does not count in the path.
  var Raw := TMemDialer.Create(Mem).Dial;
  var Stream := Listener.AcceptStream;
  WriteText(Raw, 'GET /ws?x=1 HTTP/1.1'#13#10 + Head + 'Sec-WebSocket-Version: 13'#13#10 +
    'Content-Length: 0'#13#10#13#10);
  var Server := TTask.Future<string>(
    function: string
    begin
      Result := ReadText(Stream, 2);
    end);
  var Answer := THttpReader.Create(Raw, THttpLimits.ClientDefault);
  var Head101 := Answer.ReadResponseHead;
  WriteLn('answer ', Head101.StatusCode, ' ', Head101.Headers.Value('Sec-WebSocket-Accept'));
  var Ws := TWebSocket.CreateClient(Raw, NoPing);
  Ws.SendBinary(TEncoding.UTF8.GetBytes('ok'));
  WriteLn('server read ', Server.Value);
  Ws.Close;
end;

procedure DialFailures;
begin
  WriteLn('-- the dialer: a refused handshake, and its time limits');
  var Mem := TMemListener.Create('tcp://mem:80');
  var Listener: IStreamListener := TWebSocketListener.Create(Mem, '/a', AcceptOptions);
  var Server := TTask.Future(
    procedure
    begin
      var Stream := Listener.AcceptStream;
      var Buffer: TBytes;
      SetLength(Buffer, 1);
      try
        Stream.Read(Buffer, 0, 1);
      except
        on E: Exception do
          Show(E);
      end;
    end);
  try
    TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://mem/b', ClientOptions).Dial;
  except
    on E: Exception do
      Show(E);
  end;
  Server.Wait;

  // Nobody answers: the time limit of Dial, then HandshakeTimeout, whichever comes first
  var Silent := TMemListener.Create('tcp://mem:80');
  var Options := ClientOptions;
  Options.HandshakeTimeout := 300;
  var Dialer := TWebSocketDialer.Create(TMemDialer.Create(Silent), 'ws://mem/', Options);
  try
    Dialer.Dial(100);
  except
    on E: ETimeoutError do
      Show(E);
  end;
  try
    Dialer.Dial;
  except
    on E: ETimeoutError do
      Show(E);
  end;
end;

procedure Connection;
begin
  WriteLn('-- TWebSocket as IMessageConnection');
  var S: TWebSocket;
  var C: TWebSocket;
  SocketPair(S, C, 200);
  var Server: IMessageConnection := S;
  var Client: IMessageConnection := C;
  var Data: TBytes;
  Client.SendMessage(TEncoding.UTF8.GetBytes('one'));
  Client.SendMessage(nil);
  WriteLn(Server.ReceiveMessage(Data), ' ', TEncoding.UTF8.GetString(Data));
  WriteLn(Server.ReceiveMessage(Data), ' ', Length(Data));
  // CloseSend is an empty text message; the peer can still send
  Client.CloseSend;
  WriteLn('end: ', Server.ReceiveMessage(Data), ' ', Server.ReceiveMessage(Data));
  Server.SendMessage(TEncoding.UTF8.GetBytes('reply'));
  WriteLn(Client.ReceiveMessage(Data), ' ', TEncoding.UTF8.GetString(Data));
  try
    Client.SendMessage(nil);
  except
    on E: Exception do
      Show(E);
  end;
  try
    Client.CloseSend;
  except
    on E: Exception do
      Show(E);
  end;
  var Big: TBytes;
  SetLength(Big, 201);
  try
    Server.SendMessage(Big);
  except
    on E: Exception do
      Show(E);
  end;
  // Close sends the end of messages, then the closing handshake
  var Peer := TTask.Future(
    procedure
    begin
      var Got: TBytes;
      WriteLn('client end: ', Client.ReceiveMessage(Got), ' ', Length(Got));
      Client.Close;
      WriteLn('client CloseCode ', C.CloseCode);
    end);
  Server.Close;
  Peer.Wait;
  WriteLn('server CloseCode ', S.CloseCode);

  // TWebSocket.Close sends no end of messages: the peer's ReceiveMessage raises, so that a
  // closing handshake is told from a proper end; sends after the close frame are refused as Send
  SocketPair(S, C);
  Server := S;
  Client := C;
  var Closing := TTask.Future(
    procedure
    begin
      C.Close;
    end);
  try
    Server.ReceiveMessage(Data);
  except
    on E: Exception do
      Show(E);
  end;
  Closing.Wait;
  try
    Client.CloseSend;
  except
    on E: Exception do
      Show(E);
  end;
  try
    Client.SendMessage(nil);
  except
    on E: Exception do
      Show(E);
  end;

  SocketPair(S, C);
  Server := S;
  C.SendText('not binary');
  try
    Server.ReceiveMessage(Data);
  except
    on E: Exception do
      Show(E);
  end;
  try
    C.Receive;
  except
    on E: EWebSocketError do
      Show(E);
  end;
end;

type
  TPoint = record
    X: Integer;
    Y: Integer;
  end;

procedure Channel;
begin
  WriteLn('-- TRemoteChannel over a WebSocket');
  var S: TWebSocket;
  var C: TWebSocket;
  SocketPair(S, C);
  var Server := TRemoteChannel<TPoint>.Create(S);
  var Client := TRemoteChannel<TPoint>.Create(C);
  var Echo := TTask.Future(
    procedure
    begin
      for var P in Server do
      begin
        var Q := P;
        Q.X := Q.X * 10;
        Server.Send(Q);
      end;
      // The client closed its side: the replies still go
      var Last := Default(TPoint);
      Last.X := -1;
      Last.Y := -1;
      Server.Send(Last);
      Server.Close;
    end);
  for var I := 1 to 3 do
  begin
    var P := Default(TPoint);
    P.X := I;
    P.Y := I * I;
    Client.Send(P);
  end;
  Client.Close;
  for var P in Client do
    WriteLn(P.X, ',', P.Y);
  Echo.Wait;
  WriteLn('states: ', Ord(S.State), ' ', Ord(C.State));
end;

procedure Arguments;
begin
  WriteLn('-- arguments');
  var Mem := TMemListener.Create('tls://mem:443');
  try
    TWebSocketStream.Create(nil);
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketDialer.Create(nil, 'ws://a/');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketDialer.Create(TMemDialer.Create(Mem), 'http://a/');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://a/#x');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://a/', Default(TWebSocketClientOptions));
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketDialer.Create(TMemDialer.Create(Mem), 'ws://a/').Dial(-2);
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketListener.Create(nil, '/');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketListener.Create(Mem, 'chat');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketListener.Create(Mem, '/chat?x');
  except
    on E: Exception do
      Show(E);
  end;
  try
    TWebSocketListener.Create(Mem, '/', Default(TWebSocketAcceptOptions));
  except
    on E: Exception do
      Show(E);
  end;
  WriteLn(TWebSocketListener.Create(Mem, '/secure').Address);
end;

begin
  StreamBytes;
  StreamClose;
  StreamText;
  Handshakes;
  Refusals;
  DialFailures;
  Connection;
  Channel;
  Arguments;
end.
