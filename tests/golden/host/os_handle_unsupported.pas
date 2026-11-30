// puy-test: test-ext, test-net, test-pipes
program OsHandleUnsupported;

// Handles of the runner's loopback network and named pipes in memory have no OS handle, nor
// has a stream of the program's own (docs/design/net.md 10).
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Net.Sockets, TestExt.OSHandle;

type
  TNullStream = class(TIOStream)
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
  public
    constructor Create;
  end;

constructor TNullStream.Create;
begin
  inherited Create;
end;

function TNullStream.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TNullStream.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Count;
end;

procedure Attempt(const What: string; Proc: TProc);
begin
  try
    Proc;
    WriteLn(What, ': no exception');
  except
    on E: Exception do WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:7000'));
  var Client := TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:7000'));
  Attempt('tcp lend', procedure begin Client.OSHandle end);
  Attempt('tcp detach', procedure begin Client.DetachOSHandle end);
  WriteLn('client still usable: ', Client.LocalEndPoint.Address.ToString);
  Attempt('listener lend', procedure begin Listener.OSHandle end);
  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Attempt('udp detach', procedure begin Udp.DetachOSHandle end);
  var Pipe := TNamedPipeListener.Listen('os-handle');
  Attempt('named pipe lend', procedure begin Pipe.OSHandle end);
  var Own := TNullStream.Create;
  Attempt('own stream lend', procedure begin Own.OSHandle end);
  Attempt('own stream detach', procedure begin Own.DetachOSHandle end);
  Client.Close;
  Attempt('closed stream', procedure begin Client.OSHandle end);
end.
