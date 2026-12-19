// puy-test: test-net, clock=0, random=12345
program WebSocketConnect;

// TWebSocket.Connect makes the opening handshake of RFC 6455 4.1 with a server written here over
// TTcpListener: the request (key, version, subprotocols, Origin, more headers, the user name and
// password of the URL), the frames that come with the head of the answer, the subprotocol the
// server chose, the ticket in the subprotocol and in the query, every answer the client refuses
// with EWebSocketHandshakeError, and HandshakeTimeout with a server that never answers.
uses
  System.SysUtils, System.Classes, System.Hash, System.NetEncoding, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpClient, Puy.Net.WebSocket, Puy.Tasks;

type
  // Builds the server's answer from the request.
  TAnswer = reference to function(const Request: THttpRequestHead): string;

function AcceptFor(const Request: THttpRequestHead): string;
begin
  Result := TNetEncoding.Base64.EncodeBytesToString(
    THashSHA1.GetHashBytes(Request.Headers.Value('Sec-WebSocket-Key') + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11'));
end;

// The head of a 101 answer that accepts Request, with Extra lines before the empty line.
function Accepted(const Request: THttpRequestHead; const Extra: string = ''): string;
begin
  Result := 'HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10 +
    'Sec-WebSocket-Accept: ' + AcceptFor(Request) + #13#10 + Extra + #13#10;
end;

// Accepts one connection, prints the request and writes Answer; after a 101 answer echoes the
// text messages back until the client closes.
function Serve(const Listener: TTcpListener; const Answer: TAnswer): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      var Connection := Listener.Accept;
      var Reader := THttpReader.Create(Connection, THttpLimits.ServerDefault);
      var Request := Reader.ReadRequestHead;
      WriteLn('  ', Request.Method, ' ', Request.Target);
      for var Header in Request.Headers do
        WriteLn('  ', Header.Name, ': ', Header.Value.Replace(IntToStr(Listener.LocalEndPoint.Port), '<port>'));
      var Text := Answer(Request);
      // Each character is one byte (the answers hold frames as well as text).
      var Bytes: TBytes;
      SetLength(Bytes, Length(Text));
      for var I := 1 to Length(Text) do
        Bytes[I - 1] := Byte(Ord(Text[I]));
      Connection.WriteBuffer(Bytes, Length(Bytes));
      if not Text.StartsWith('HTTP/1.1 101') then
      begin
        Connection.Close;
        Exit;
      end;
      // A client that refused the answer drops the connection (1006).
      var Ws := TWebSocket.CreateServer(Connection);
      try
        for var Msg in Ws do
          Ws.SendText('echo ' + Msg.Text);
      except
        on EWebSocketError do
        begin
        end;
      end;
    end);
end;

function Options: TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
end;

procedure Exchange(const Listener: TTcpListener; const Path: string; const Given: TWebSocketClientOptions;
  const Answer: TAnswer);
begin
  var Server := Serve(Listener, Answer);
  var Ws := TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + Path, Given);
  WriteLn('  state=', Ord(Ws.State), ' subprotocol=[', Ws.Subprotocol, '] accept=',
    Ws.ResponseHeaders.Value('Sec-WebSocket-Accept'));
  Ws.SendText('ping');
  WriteLn('  ', Ws.Receive.Text);
  Ws.Close;
  Server.Wait;
end;

procedure Refused(const Listener: TTcpListener; const Title: string; const Given: TWebSocketClientOptions;
  const Answer: TAnswer);
begin
  WriteLn(Title);
  var Server := Serve(Listener, Answer);
  try
    TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/', Given);
    WriteLn('  connected');
  except
    on E: EWebSocketHandshakeError do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' (status ', E.StatusCode, ', ', E.ResponseHeaders.Count,
        ' headers, close code ', E.CloseCode, ')');
  end;
  Server.Wait;
end;

begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));

  WriteLn('a plain handshake, and a first frame with the head of the answer');
  Exchange(Listener, '/chat?room=1', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request) + #$81#$05'hello';
    end);

  WriteLn('subprotocols, Origin, more headers and the user name and password of the URL');
  var Given := Options;
  Given.Subprotocols := ['v2.chat', 'v1.chat'];
  Given.Origin := 'https://app.test';
  Given.Headers := THttpHeaders.Create;
  Given.Headers.Add('X-Trace', 'abc');
  Given.Headers.Add('Proxy-Authorization', 'Basic c2VjcmV0');
  var Server := Serve(Listener,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Protocol: v1.chat'#13#10);
    end);
  var Ws := TWebSocket.Connect('ws://user:p%40ss@127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/', Given);
  WriteLn('  subprotocol=', Ws.Subprotocol);
  Ws.Close;
  Server.Wait;

  WriteLn('a ticket in the subprotocol, and a server that chooses the ticket: no subprotocol');
  Given := Options;
  Given.Subprotocols := ['chat'];
  Given.Ticket := 'abc.DEF-1_2';
  Server := Serve(Listener,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Protocol: puy.ticket.abc.DEF-1_2'#13#10);
    end);
  Ws := TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/', Given);
  WriteLn('  subprotocol=[', Ws.Subprotocol, ']');
  Ws.Close;
  Server.Wait;

  WriteLn('a ticket in the query, after the query of the URL');
  Given.TicketPlacement := TWebSocketTicketPlacement.Query;
  Server := Serve(Listener,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request);
    end);
  TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/chat?room=1', Given).Close;
  Server.Wait;

  WriteLn('the caller''s Authorization wins over the URL');
  Given := Options;
  Given.Headers := THttpHeaders.Create;
  Given.Headers.Add('Authorization', 'Bearer t');
  Server := Serve(Listener,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request);
    end);
  TWebSocket.Connect('ws://user@127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/', Given).Close;
  Server.Wait;

  Refused(Listener, 'a status other than 101', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 404 Not Found'#13#10'Content-Length: 0'#13#10#13#10;
    end);
  Refused(Listener, 'a redirect is not followed', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 302 Found'#13#10'Location: /elsewhere'#13#10'Content-Length: 0'#13#10#13#10;
    end);
  Refused(Listener, 'no Upgrade: websocket', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: h2c'#13#10'Connection: Upgrade'#13#10 +
        'Sec-WebSocket-Accept: ' + AcceptFor(Request) + #13#10#13#10;
    end);
  Refused(Listener, 'no Connection: upgrade', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10'Connection: keep-alive'#13#10 +
        'Sec-WebSocket-Accept: ' + AcceptFor(Request) + #13#10#13#10;
    end);
  Refused(Listener, 'a wrong Sec-WebSocket-Accept', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10 +
        'Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo='#13#10#13#10;
    end);
  Refused(Listener, 'no Sec-WebSocket-Accept', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := 'HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10#13#10;
    end);
  Refused(Listener, 'an extension that was not offered', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Extensions: permessage-deflate'#13#10);
    end);
  Refused(Listener, 'a subprotocol when none was offered', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Protocol: chat'#13#10);
    end);
  Given := Options;
  Given.Subprotocols := ['chat'];
  Refused(Listener, 'a subprotocol that was not offered', Given,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Protocol: Chat'#13#10);
    end);
  Refused(Listener, 'two subprotocols', Given,
    function(const Request: THttpRequestHead): string
    begin
      Result := Accepted(Request, 'Sec-WebSocket-Protocol: chat'#13#10'Sec-WebSocket-Protocol: chat'#13#10);
    end);
  Refused(Listener, 'the server closes without an answer', Options,
    function(const Request: THttpRequestHead): string
    begin
      Result := '';
    end);

  WriteLn('a server that never answers');
  Given := Options;
  Given.HandshakeTimeout := 200;
  var Silent := TTask.Future(
    procedure
    begin
      var Connection := Listener.Accept;
      THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
      // The client closes the connection when its time is up.
      var Buffer: TBytes;
      SetLength(Buffer, 16);
      WriteLn('  the server reads ', Connection.Read(Buffer, 0, 16), ' more bytes');
    end);
  try
    TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Listener.LocalEndPoint.Port) + '/', Given);
  except
    on E: ETimeoutError do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  Silent.Wait;

  Listener.Close;
end.
