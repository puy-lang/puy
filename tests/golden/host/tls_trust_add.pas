// puy-test: native-only, tls, test-ext, test-net=native
// A connection's TTlsTrust adds a CA for that connection only; others keep the default trust.
program tls_trust_add;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure Echo(const Trust: TTlsTrust);
begin
  var Options := Default(TTlsClientOptions);
  Options.Trust := Trust;
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('other-ca')), Options);
  try
    Tls.Handshake;
    WriteLn('handshake ok');
  except
    on E: ETlsError do WriteLn(E.Reason, ': ', E.Message);
  end;
end;

begin
  Echo(nil);
  var Trust := TTlsTrust.Create;
  Trust.AddCertificates(TlsTestRootPem('other'));
  Echo(Trust);
  // Adding a CA keeps the default trust (here the test CA in the simulated OS store).
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('echo')));
  Tls.Handshake;
  WriteLn('default ok');
end.
