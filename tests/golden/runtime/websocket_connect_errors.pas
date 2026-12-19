program websocket_connect_errors;

// TWebSocket.Connect checks the URL and the options before any connection is made (with the
// ticket and the names reserved for it), and TWebSocketClientOptions.Default holds the
// documented defaults.
uses System.SysUtils, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.Transport, Puy.Net.WebSocket;

// Checks Url and Options as TWebSocket.Connect does, without connecting (TWebSocketDialer.Create
// makes the same checks and no I/O).
procedure Check(const Title, Url: string; const Options: TWebSocketClientOptions);
begin
  try
    TWebSocketDialer.Create(TTransport.Dialer('tcp://127.0.0.1:1'), Url, Options);
    WriteLn(Title, ': accepted');
  except
    on E: Exception do
      WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Attempt(const Title, Url: string; const Options: TWebSocketClientOptions);
begin
  try
    TWebSocket.Connect(Url, Options);
    WriteLn(Title, ': connected');
  except
    on E: Exception do
      WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var D := TWebSocketClientOptions.Default;
  WriteLn('MaxMessageSize=', D.WebSocket.MaxMessageSize, ' HandshakeTimeout=', D.HandshakeTimeout,
    ' Headers=', D.Headers = nil, ' Subprotocols=', Length(D.Subprotocols), ' Origin=[', D.Origin,
    '] MaxHeaderBytes=', D.Limits.MaxHeaderBytes, ' BypassLoopback=', D.Proxy.BypassLoopback,
    ' ServerName=[', D.Tls.ServerName, '] Ticket=[', D.Ticket, '] TicketPlacement=', Ord(D.TicketPlacement));

  Attempt('http scheme', 'http://a.test/', D);
  Attempt('no host', 'ws:/path', D);
  Attempt('fragment', 'ws://a.test/#top', D);
  Attempt('empty fragment', 'ws://a.test/#', D);
  Attempt('not a URL', 'a.test/chat', D);

  var O := D;
  O.HandshakeTimeout := -2;
  Attempt('timeout', 'ws://a.test/', O);
  O := D;
  O.WebSocket.MaxMessageSize := 124;
  Attempt('message size', 'ws://a.test/', O);
  O := D;
  O.Limits.MaxStartLine := 0;
  Attempt('limits', 'ws://a.test/', O);
  var Reserved: TArray<string> := ['host', 'Upgrade', 'CONNECTION', 'Origin', 'Sec-WebSocket-Key',
    'sec-websocket-protocol', 'Sec-WebSocket-Anything'];
  for var Name in Reserved do
  begin
    O := D;
    O.Headers := THttpHeaders.Create;
    O.Headers.Add('X-Fine', '1');
    O.Headers.Add(Name, 'x');
    Attempt('header ' + Name, 'ws://a.test/', O);
  end;
  var Lists: TArray<TArray<string>> := [['chat', 'a b'], [''], ['a/b'], ['chat', 'v2', 'chat']];
  for var List in Lists do
  begin
    O := D;
    O.Subprotocols := List;
    Attempt('subprotocols ' + string.Join('|', List), 'ws://a.test/', O);
  end;
  // The names of the ticket are reserved.
  var Marks: TArray<TArray<string>> := [['chat', 'puy.ticket'], ['puy.ticket.abc'], ['Puy.Ticket']];
  for var List in Marks do
  begin
    O := D;
    O.Subprotocols := List;
    Check('subprotocols ' + string.Join('|', List), 'ws://a.test/', O);
  end;
  // A ticket is letters, digits, '-', '_' and '.' only.
  var Tickets: TArray<string> := ['a b', 'a=b', 'a,b', 'é', 'a+b'];
  for var Ticket in Tickets do
  begin
    O := D;
    O.Ticket := Ticket;
    Check('ticket ' + Ticket, 'ws://a.test/', O);
  end;
  // In the query, a ticket of the URL is not sent twice; in the subprotocol it does not matter
  var Urls: TArray<string> := ['ws://a.test/?ticket=x', 'ws://a.test/?a=1&ticket', 'ws://a.test/?%74icket=x',
    'ws://a.test/?tickets=x', 'ws://a.test/?x=ticket'];
  for var Url in Urls do
  begin
    O := D;
    O.Ticket := 'abc';
    O.TicketPlacement := TWebSocketTicketPlacement.Query;
    Check('query ' + Url, Url, O);
    O.TicketPlacement := TWebSocketTicketPlacement.Subprotocol;
    Check('subprotocol ' + Url, Url, O);
  end;
  // The URL is checked before the options.
  Attempt('both', 'http://a.test/', O);
end.
