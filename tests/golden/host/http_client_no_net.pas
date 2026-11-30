// puy-test: no-net, clock=0
program HttpClientNoNet;

// Without the network a request fails when it connects, with the exception of the sockets.

uses
  System.SysUtils, Puy.Net.HttpClient;

begin
  var Client := THTTPClient.Create;
  try
    Client.Get('http://example.test/');
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end.
