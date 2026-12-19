program WebSocketCloseTimeout;

// CloseTimeout in the browser (README.md 12.2 of Puy.Net.WebSocket): a peer that answers no
// close frame ends the connection at CloseTimeout, whether Close waits for the answer itself or
// another task is receiving, as on the other targets.

uses
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Diagnostics,
  System.SysUtils;

var
  Base: string;

function Silent: TWebSocket;
begin
  var Options := TWebSocketClientOptions.Default;
  Options.WebSocket.CloseTimeout := 200;
  Result := TWebSocket.Connect(Base + '/silent', Options);
end;

begin
  Base := GetEnvironmentVariable('PUY_TEST_WEBSOCKET_URL');

  var Ws := Silent;
  var Clock := TStopwatch.StartNew;
  Ws.Close;
  WriteLn('close returned: ', Ord(Ws.State), ' ', Ws.CloseCode, ' ', Clock.ElapsedMilliseconds < 2000);

  Ws := Silent;
  var Receiver := TTask.Future<string>(
    function: string
    begin
      try
        Ws.Receive;
        Result := 'received';
      except
        on E: EWebSocketClosed do
          Result := E.ClassName + ': ' + E.Message + ' (' + IntToStr(E.CloseCode) + ')';
      end;
    end
  );
  Sleep(50);
  Clock := TStopwatch.StartNew;
  Ws.Close;
  WriteLn('receiver: ', Receiver.Value);
  WriteLn('state: ', Ord(Ws.State), ' ', Ws.CloseCode, ' ', Clock.ElapsedMilliseconds < 2000);
end.
