// puy-test: native-only, tls, test-ext, test-net=native
// Explicit handshake is idempotent and makes the verified DER chain available.
program tls_client_explicit_handshake;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Net.Sockets, TestExt.Tls;

begin
  var Client := TTcpClient.Connect('127.0.0.1', Word(StartTlsServer('echo')));
  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  var Tls := TTlsStream.Create(Client, Options);
  try
    WriteLn(Tls.ProtocolVersion);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  // A deadline makes the native runtime offload the handshake rather than run it inline.
  Tls.ReadTimeout := 5000;
  Tls.Handshake;
  WriteLn(Tls.ProtocolVersion);
  Tls.Handshake;
  var Certificates := Tls.PeerCertificates;
  WriteLn(Length(Certificates));
  WriteLn(Certificates[0][0] = $30);
  Tls.Close;
end.
