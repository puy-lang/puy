// puy-test: native-only, test-ext, test-net=native
program OsHandleTcp;

// TCP sockets of the native host lend their OS handle to an extension and hand it over
// (docs/design/net.md 10). Ports come from the OS, so the output shows only comparisons.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, TestExt.OSHandle;

function ReadText(Stream: TTcpClient): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

procedure Show(const What: string; Handle: TOSHandle);
begin
  WriteLn(What, ': Detached=', Handle.Detached, ' Closed=', Handle.Closed,
    ' open=', HandleOpen(Handle));
end;

begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Target := Listener.LocalEndPoint;
  var Client := TTcpClient.Connect(Target);
  var Server := Listener.Accept;

  // Lent: the extension asks the OS about the same socket.
  var Lent := Client.OSHandle;
  Show('lent', Lent);
  WriteLn('client port matches: ', HandleSocketPort(Lent) = Client.LocalEndPoint.Port);
  WriteLn('listener port matches: ', HandleSocketPort(Listener.OSHandle) = Target.Port);
  WriteLn('take of a lent handle: ', TakeAndWrite(Lent, TEncoding.UTF8.GetBytes('x')));

  // Handed over: the client is closed, and the extension writes and closes the socket.
  var Detached := Client.DetachOSHandle;
  Show('detached', Detached);
  Show('lent after detach', Lent);
  try
    Client.WriteText('late');
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    HandleCheck(Lent);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('taken: ', TakeAndWrite(Detached, TEncoding.UTF8.GetBytes('from the extension')));
  Show('taken', Detached);
  WriteLn('taken again: ', TakeAndWrite(Detached, TEncoding.UTF8.GetBytes('x')));
  WriteLn('server read: ', ReadText(Server));

  // A pin keeps the OS handle open across a close, and refuses to hand it over.
  var Second := TTcpClient.Connect(Target);
  var Held := Second.OSHandle;
  WriteLn('open after close: ', HoldDuring(Held,
    procedure
    begin
      try
        Second.DetachOSHandle;
      except
        on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
      end;
      Second.Close;
      WriteLn('closed while held: ', Held.Closed);
    end));
  Show('after the hold', Held);

  // Listeners and UDP sockets lend and hand over their handles too.
  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  WriteLn('udp port matches: ', HandleSocketPort(Udp.OSHandle) = Udp.LocalEndPoint.Port);
  var UdpHandle := Udp.DetachOSHandle;
  Show('udp detached', UdpHandle);
  try
    WriteLn(Udp.LocalEndPoint.ToString);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var ListenerHandle := Listener.DetachOSHandle;
  WriteLn('listener port matches: ', HandleSocketPort(ListenerHandle) = Target.Port);
  try
    Listener.Accept;
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Listener.OSHandle;
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
