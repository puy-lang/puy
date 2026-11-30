// puy-test: native-only, tls, test-ext, test-net=native
// TLS can wrap a TCP stream already used to exchange a plaintext command.
program tls_client_starttls;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Net.Sockets, TestExt.Tls;

begin
  var Client := TTcpClient.Connect('127.0.0.1', Word(StartTlsServer('starttls')));
  var Command := TEncoding.UTF8.GetBytes('STARTTLS'#10);
  Client.WriteBuffer(Command, Length(Command));
  var Ack: TBytes;
  SetLength(Ack, 3);
  Client.ReadBuffer(Ack, 3);
  Write(TEncoding.UTF8.GetString(Ack));

  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  var Tls := TTlsStream.Create(Client, Options);
  var Hello := TEncoding.UTF8.GetBytes('hello');
  Tls.WriteBuffer(Hello, Length(Hello));
  Tls.ReadBuffer(Hello, Length(Hello));
  WriteLn(TEncoding.UTF8.GetString(Hello));
  Tls.Close;
end.
