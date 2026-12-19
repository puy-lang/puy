program WebSocketTicket;

// TWebSocketClientOptions.Ticket in the browser (docs/design/websocket.md 3.13.5, 3.12): a ticket
// the server issued (over its endpoint /ticket) lets the client in to /secure, carried in the
// subprotocol or in the query, with the same code as on the other targets. Without a ticket,
// and with a used one, the server refuses the handshake, which the browser reports without a
// status code.

uses
  Puy.Net.WebSocket,
  System.SysUtils;

var
  Base: string;

function NewTicket: string;
begin
  var Ws := TWebSocket.Connect(Base + '/ticket');
  Result := Ws.Receive.Text;
  Ws.Close;
end;

procedure Enter(const Ticket: string; Placement: TWebSocketTicketPlacement);
begin
  var Options := TWebSocketClientOptions.Default;
  Options.Ticket := Ticket;
  Options.TicketPlacement := Placement;
  try
    var Ws := TWebSocket.Connect(Base + '/secure', Options);
    WriteLn('  ', Ws.Receive.Text, ', subprotocol "', Ws.Subprotocol, '"');
    Ws.SendText('ping');
    WriteLn('  echo: ', Ws.Receive.Text);
    Ws.Close;
  except
    on E: EWebSocketHandshakeError do
      WriteLn('  refused: ', E.StatusCode, ' ', E.CloseCode, ' ', E.Message.Contains('failed'));
  end;
end;

begin
  Base := GetEnvironmentVariable('PUY_TEST_WEBSOCKET_URL');
  WriteLn('in the subprotocol:');
  var Ticket := NewTicket;
  Enter(Ticket, TWebSocketTicketPlacement.Subprotocol);
  WriteLn('in the query:');
  Enter(NewTicket, TWebSocketTicketPlacement.Query);
  WriteLn('used again:');
  Enter(Ticket, TWebSocketTicketPlacement.Subprotocol);
  WriteLn('without a ticket:');
  Enter('', TWebSocketTicketPlacement.Subprotocol);
end.
