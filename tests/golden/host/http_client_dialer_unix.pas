// puy-test: test-net, clock=0
program HttpClientDialerUnix;

// The HTTP connection goes to the Unix socket while the HTTP target and Host come from the URL.
uses
  Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.Sockets, Puy.Tasks;

begin
  var Listener := TUnixListener.Listen('./http-dialer.sock');
  var Server := TTask.Future(
    procedure
    begin
      var Stream := Listener.Accept(5000);
      var Reader := THttpReader.Create(Stream, THttpLimits.ServerDefault);
      var Request := Reader.ReadRequestHead;
      WriteLn(Request.Method, ' ', Request.Target, ' Host=', Request.Headers.Value('Host'));
      Stream.WriteText('HTTP/1.1 200 OK'#13#10'Content-Length: 5'#13#10'Connection: close'#13#10#13#10'hello');
      Stream.Close;
    end);
  var Client := THTTPClient.Create;
  Client.ConnectionTimeout := 5000;
  Client.ResponseTimeout := 5000;
  Client.Dialer := TUnixDialer.Create(Listener.Path);
  WriteLn(Client.Get('http://unix.test:8080/socket?x=1').ContentAsString);
  Server.Wait;
  Listener.Close;
end.
