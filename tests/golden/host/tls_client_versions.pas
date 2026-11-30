// puy-test: native-only, tls, test-ext, test-net=native
// TLS 1.2 works by default and receives the protocol-version alert with a TLS 1.3 minimum.
program tls_client_versions;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('tls12')));
  Tls.Handshake;
  WriteLn(Tls.ProtocolVersion);
  Tls.Close;

  var Options := Default(TTlsClientOptions);
  Options.MinVersion := TTlsVersion.Tls13;
  Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('tls12')), Options);
  try
    Tls.Handshake;
  except
    on E: ETlsError do WriteLn(E.Reason, ': ', E.Message);
  end;
  Tls.Close;
end.
