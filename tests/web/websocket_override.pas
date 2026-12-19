program WebSocketOverride;

// Puy.Net.WebSocket over network.webSocket (docs/spec/web.md 4.10): check-web gives the case a
// function of the runner (crates/puy-testsuite/web/run.mjs, the section websocket) in place of
// the host's WebSocket. Its socket opens with the first subprotocol asked for, answers each
// message with the URL it was made for, and closes with the code and the reason it was given. A
// value that is not a socket fails the connection.

uses
  Puy.Net.WebSocket,
  System.SysUtils;

begin
  var Options := TWebSocketClientOptions.Default;
  Options.Subprotocols := ['puy.fake', 'other'];
  var Ws := TWebSocket.Connect('ws://fake.test/echo?x=1', Options);
  WriteLn('subprotocol: ', Ws.Subprotocol);
  Ws.SendText('héllo');
  var Msg := Ws.Receive;
  WriteLn('text: ', Msg.IsText, ' ', Msg.Text);
  Ws.SendBinary([1, 2, 255]);
  Msg := Ws.Receive;
  WriteLn('binary: ', Msg.IsText, ' ', Length(Msg.Data), ' ', Msg.Data[2]);
  Ws.Close(1000, 'done');
  WriteLn('closed: ', Ws.CloseCode, ' ', Ws.CloseReason);
  try
    TWebSocket.Connect('ws://fake.test/not-a-socket');
    WriteLn('not a socket: connected');
  except
    on E: Exception do
      WriteLn('not a socket: ', E.ClassName, ': ', E.Message);
  end;
end.
