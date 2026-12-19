program WebSocketEcho;

// The browser's WebSocket client (docs/design/wasm.md 4.7) exchanges messages with the native
// server of check-web (crates/puy-testsuite/web/websocket_server.pas): text and binary messages
// both ways, the subprotocol the server chose, a message received while another task sends, the
// closing handshake begun by the client and by the server, a receive given up while a message
// waits, and the transport of ws://.

uses
  Puy.IO,
  Puy.Net.Transport,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.SysUtils;

var
  Base: string;

procedure RoundTrip;
begin
  var Options := TWebSocketClientOptions.Default;
  Options.Subprotocols := ['puy.echo', 'other'];
  var Ws := TWebSocket.Connect(Base + '/echo', Options);
  WriteLn('state: ', Ord(Ws.State), ', subprotocol: ', Ws.Subprotocol);
  WriteLn('response headers: ', Ws.ResponseHeaders.Count);
  Ws.SendText('héllo, 世界');
  var Msg := Ws.Receive;
  WriteLn('text: ', Msg.IsText, ' ', Msg.Text);
  Ws.SendBinary([0, 1, 254, 255]);
  Msg := Ws.Receive;
  WriteLn('binary: ', Msg.IsText, ' ', Length(Msg.Data), ' ', Msg.Data[2]);
  // A large message, sent while another task waits to receive it
  var Big: TBytes;
  SetLength(Big, 200000);
  Big[199999] := 7;
  var Received := TTask.Future<Integer>(
    function: Integer
    begin
      var M := Ws.Receive;
      Result := Length(M.Data) + M.Data[199999];
    end
  );
  Ws.SendBinary(Big);
  WriteLn('large: ', Received.Value);
  // A receive given up at once, while a message waits in the glue, leaves it for the next one
  Ws.SendText('kept');
  Sleep(200);
  try
    TTask.WithTimeout(
      0,
      procedure
      begin
        Ws.Receive;
      end
    );
    WriteLn('given up: received');
  except
    on E: ETimeoutError do
      WriteLn('given up: ', E.ClassName);
  end;
  WriteLn('next: ', Ws.Receive.Text);
  Ws.Close(1000, 'done');
  WriteLn('closed: ', Ord(Ws.State), ' ', Ws.CloseCode);
  try
    Ws.SendText('late');
  except
    on E: EWebSocketClosed do
      WriteLn('after close: ', E.Message);
  end;
end;

procedure ClosedByServer;
begin
  var Ws := TWebSocket.Connect(Base + '/close');
  WriteLn('subprotocol: "', Ws.Subprotocol, '"');
  Ws.SendText('bye?');
  try
    Ws.Receive;
  except
    on E: EWebSocketClosed do
      WriteLn('server closed: ', E.Message, ' (', E.CloseCode, ' ', E.CloseReason, ')');
  end;
  WriteLn('state: ', Ord(Ws.State), ', code: ', Ws.CloseCode, ', reason: ', Ws.CloseReason);
end;

procedure ForIn;
begin
  var Ws := TWebSocket.Connect(Base + '/close');
  Ws.SendText('x');
  var Count := 0;
  for var Msg in Ws do
    Inc(Count);
  WriteLn('for-in ended after ', Count, ' messages with ', Ws.CloseCode);
end;

procedure OverTransport;
begin
  var Stream := TTransport.Dial(Base + '/echo');
  var Data: TBytes := [1, 2, 3];
  Stream.WriteBuffer(Data, 3);
  var Buffer: TBytes;
  SetLength(Buffer, 3);
  Stream.ReadBuffer(Buffer, 3);
  WriteLn('transport: ', Buffer[0], Buffer[1], Buffer[2]);
  Stream.Close;
end;

begin
  Base := GetEnvironmentVariable('PUY_TEST_WEBSOCKET_URL');
  RoundTrip;
  ClosedByServer;
  ForIn;
  OverTransport;
end.
