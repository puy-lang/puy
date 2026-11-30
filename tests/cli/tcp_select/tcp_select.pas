program TcpSelect;

// The select backend waits for connects, accepts, reads and writes, and reports a refused
// connect (Windows reports it in the exception set).
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Platform, Puy.Tasks;

begin
  Assert(TCapabilities.IOBackend = TIOBackend.Select);
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Target := Listener.LocalEndPoint;
  var Server := TTask.Future<Integer>(
    function: Integer
    begin
      var Connection := Listener.Accept(10000);
      var Data: TBytes;
      SetLength(Data, 1024 * 1024);
      Result := 0;
      var Count := Connection.Read(Data, Length(Data));
      while Count > 0 do
      begin
        Result := Result + Count;
        Count := Connection.Read(Data, Length(Data));
      end;
    end);
  var Client := TTcpClient.Connect(Target, 10000);
  var Data: TBytes;
  SetLength(Data, 4 * 1024 * 1024);
  Client.Write(Data, Length(Data));
  Client.ShutdownWrite;
  WriteLn('server read ', Server.Value, ' bytes');
  Client.Close;
  Listener.Close;
  try
    TTcpClient.Connect(Target, 10000);
  except
    on E: ESocketError do WriteLn(E.ErrorKind);
  end;
end.
