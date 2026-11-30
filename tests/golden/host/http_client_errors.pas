// puy-test: test-net, clock=1795178096000000000
program HttpClientErrors;

// The timeouts of THTTPClient (connecting, sending, waiting for the response), the checks of
// its properties, and the URLs and methods it refuses.

uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpClient, Puy.Tasks;

procedure Expect(const What: string; const Proc: TProc);
begin
  var Clock := TStopwatch.StartNew;
  try
    Proc;
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message, ' (', Clock.ElapsedMilliseconds, ' ms)');
  end;
end;

begin
  var Client := THTTPClient.Create;

  WriteLn('-- timeouts');
  Client.ConnectionTimeout := 500;
  Expect('connect',
    procedure
    begin
      Client.Get('http://silent.test/');
    end);
  Client.ConnectionTimeout := 60000;

  // A server that accepts and never reads nor answers.
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Base := 'http://' + Listener.LocalEndPoint.ToString;
  var Accepted: TArray<TTcpClient> := nil;
  var Acceptor := TTask.Future(
    procedure
    begin
      for var I := 1 to 3 do
        Accepted := Accepted + [Listener.Accept];
    end);
  Client.ResponseTimeout := 300;
  Expect('response',
    procedure
    begin
      Client.Get(Base + '/slow');
    end);
  Client.SendTimeout := 200;
  var Big: TBytes;
  SetLength(Big, 1048576);
  Expect('send',
    procedure
    begin
      Client.Post(Base + '/big', TBytesStream.Create(Big));
    end);
  Client.ResponseTimeout := -1;
  Expect('the whole request in TTask.WithTimeout',
    procedure
    begin
      TTask.WithTimeout(700,
        procedure
        begin
          Client.Get(Base + '/forever');
        end);
    end);
  Acceptor.Wait;
  Listener.Close;

  WriteLn('-- properties');
  Expect('ConnectionTimeout := -2',
    procedure
    begin
      Client.ConnectionTimeout := -2;
    end);
  Expect('SendTimeout := -2',
    procedure
    begin
      Client.SendTimeout := -2;
    end);
  Expect('ResponseTimeout := -2',
    procedure
    begin
      Client.ResponseTimeout := -2;
    end);
  Expect('MaxRedirects := -1',
    procedure
    begin
      Client.MaxRedirects := -1;
    end);
  Expect('Limits := Default',
    procedure
    begin
      Client.Limits := Default(THttpLimits);
    end);
  Expect('CustomHeaders[''A B'']',
    procedure
    begin
      Client.CustomHeaders['A B'] := 'x';
    end);
  WriteLn(Client.ConnectionTimeout, ' ', Client.SendTimeout, ' ', Client.ResponseTimeout, ' ',
    Client.MaxRedirects, ' ', Client.Limits.MaxStartLine);

  WriteLn('-- URLs and methods');
  Expect('ws',
    procedure
    begin
      Client.Get('ws://example.test/');
    end);
  Expect('ftp',
    procedure
    begin
      Client.Get('ftp://example.test/');
    end);
  Expect('no host',
    procedure
    begin
      Client.Get('http:/path');
    end);
  Expect('not absolute',
    procedure
    begin
      Client.Get('example.test/a');
    end);
  Expect('unknown host',
    procedure
    begin
      Client.Get('http://nowhere.test/');
    end);
  Expect('refused',
    procedure
    begin
      Client.Get('http://127.0.0.1:9/');
    end);
  Expect('method',
    procedure
    begin
      Client.Execute('GE T', 'http://localhost:9/');
    end);
end.
