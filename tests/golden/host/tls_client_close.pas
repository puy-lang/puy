// puy-test: native-only, tls, test-ext, test-net=native
// Only a TLS close alert means EOF, and a borrowed transport remains open.
program tls_client_close;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Net.Sockets, TestExt.Tls;

begin
  var Client := TTcpClient.Connect('127.0.0.1', Word(StartTlsServer('hello-close')));
  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  var Tls := TTlsStream.Create(Client, Options, False);
  var Hello: TBytes;
  SetLength(Hello, 5);
  Tls.ReadBuffer(Hello, 5);
  WriteLn(TEncoding.UTF8.GetString(Hello));
  WriteLn(Tls.Read(Hello, 5));
  // Force the close write to raise after the peer has closed its side of the connection.
  Client.ShutdownWrite;
  Tls.Close;
  Tls.Close;
  WriteLn(Client.LocalEndPoint.Port > 0);
  Client.Close;

  Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('hello-truncate')));
  Tls.ReadBuffer(Hello, 5);
  WriteLn(TEncoding.UTF8.GetString(Hello));
  try
    WriteLn(Tls.Read(Hello, 5));
  except
    on E: ETlsError do WriteLn(E.Reason, ': ', E.Message);
  end;
  Tls.Close;
end.
