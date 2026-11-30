// puy-test: native-only, tls, test-ext, test-net=native
// An IP literal is authenticated against the certificate's IP SAN.
program tls_client_ip_name;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

begin
  var Port := StartTlsServer('echo');
  var Tls := TTlsStream.Connect('127.0.0.1', Word(Port));
  Tls.Handshake;
  WriteLn(Tls.ProtocolVersion);
  Tls.Close;
end.
