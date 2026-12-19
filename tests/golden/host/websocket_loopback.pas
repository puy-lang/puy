// puy-test: test-net, random=12345
program WebSocketLoopback;

// Two WebSockets over a loopback TCP connection exchange messages, and the closing handshake
// ends from either side: Close with no task receiving waits for the peer's close frame, and
// Close while another task receives returns at once and ends that task's for-in loop.
uses System.SysUtils, Puy.Net.Sockets, Puy.Net.WebSocket, Puy.Tasks;

procedure ClientCloses;
begin
  WriteLn('the client closes');
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<string>(
    function: string
    begin
      var Ws := TWebSocket.CreateServer(Listener.Accept);
      for var Msg in Ws do
        if Msg.IsText then
          Ws.SendText('echo ' + Msg.Text)
        else
          Ws.SendBinary(Msg.Data + Msg.Data);
      Result := Format('server: code=%d reason=%s state=%d', [Ws.CloseCode, Ws.CloseReason, Ord(Ws.State)]);
    end);
  var Ws := TWebSocket.CreateClient(TTcpClient.Connect(Listener.LocalEndPoint));
  Ws.SendText('hello');
  WriteLn(Ws.Receive.Text);
  Ws.SendBinary([1, 2, 3]);
  WriteLn(Length(Ws.Receive.Data));
  Ws.Ping([7]);
  Ws.SendText('after ping');
  WriteLn(Ws.Receive.Text);
  Ws.Close(1000, 'bye');
  WriteLn(Server.Value);
  WriteLn(Format('client: code=%d reason=%s state=%d', [Ws.CloseCode, Ws.CloseReason, Ord(Ws.State)]));
  Listener.Close;
end;

procedure ServerCloses;
begin
  WriteLn('the server closes while another task receives');
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<string>(
    function: string
    begin
      var Ws := TWebSocket.CreateServer(Listener.Accept);
      var Receiver := TTask.Future<string>(
        function: string
        begin
          Result := '';
          for var Msg in Ws do
            Result := Result + Msg.Text + ' ';
          Result := Result + Format('(code=%d)', [Ws.CloseCode]);
        end);
      Ws.SendText('one');
      Ws.SendText('two');
      TTask.Yield;
      try
        Ws.Receive;
      except
        on E: EInvalidOperation do
          WriteLn(E.Message);
      end;
      Ws.Close(4000, 'server done');
      Result := 'server close returned in state ' + IntToStr(Ord(Ws.State)) + '; received ' + Receiver.Value;
    end);
  var Ws := TWebSocket.CreateClient(TTcpClient.Connect(Listener.LocalEndPoint));
  var Received := '';
  for var Msg in Ws do
  begin
    Received := Received + Msg.Text + ' ';
    if Msg.Text = 'two' then
      Ws.SendText('three');
  end;
  WriteLn('client received ', Received, Format('(code=%d reason=%s)', [Ws.CloseCode, Ws.CloseReason]));
  WriteLn(Server.Value);
  Listener.Close;
end;

begin
  ClientCloses;
  ServerCloses;
end.
