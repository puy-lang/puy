// puy-test: native-only, tls, test-ext, test-net=native
// Bypassing certificate verification emits W0033 and still permits encrypted I/O.
program tls_client_accept_any;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

begin
  var Options := Default(TTlsClientOptions);
  Options.DangerousAcceptAnyCertificate := True;
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('untrusted')), Options);
  var Hello := TEncoding.UTF8.GetBytes('hello');
  Tls.WriteBuffer(Hello, Length(Hello));
  Tls.ReadBuffer(Hello, Length(Hello));
  WriteLn(TEncoding.UTF8.GetString(Hello));
  WriteLn(Length(Tls.PeerCertificates));
  Tls.Close;
end.
