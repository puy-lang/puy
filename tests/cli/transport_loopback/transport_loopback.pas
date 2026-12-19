program TransportLoopback;

// TTransport over the OS: TCP on the loopback, a Unix domain socket in the temporary folder,
// and pipe: (a named pipe on Windows, a Unix domain socket elsewhere).
uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.IO, Puy.Net.Transport, Puy.OS, Puy.Tasks;

function ReadText(Stream: TIOStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

// Listens on the address, then dials what the listener reports and exchanges five bytes.
function Exchange(const Address: string): string;
begin
  var Listener := TTransport.Listen(Address);
  var Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream(10000);
      Result := ReadText(Stream, 5);
      Stream.WriteText(UpperCase(Result));
      Stream.Close;
    end);
  var Client := TTransport.Dial(Listener.Address, 10000);
  Client.WriteText('hello');
  Result := 'server got ' + Server.Value + ', client got ' + ReadText(Client, 5);
  Client.Close;
  Listener.Close;
end;

begin
  WriteLn('tcp: ', Exchange('tcp://127.0.0.1:0'));
  var Path := TPath.Combine(TPath.GetTempPath, 'puy-transport-' + IntToStr(GetProcessId));
  WriteLn('unix: ', Exchange('unix:' + Path));
  Assert(not FileExists(Path));
  WriteLn('pipe: ', Exchange('pipe:puy-transport-' + IntToStr(GetProcessId)));
end.
