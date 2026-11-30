// puy-test: native-only, tls, test-ext, test-net=native
// Exclusions by certificate or public key reject a path and name the certificate.
program tls_trust_exclude;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure Check(const Trust: TTlsTrust; const Expected: string);
begin
  var Options := Default(TTlsClientOptions);
  Options.Trust := Trust;
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('echo')), Options);
  try
    Tls.Handshake;
    WriteLn('handshake ok');
  except
    on E: ETlsError do
    begin
      WriteLn(E.Reason);
      WriteLn(E.BlockedCertificate = Expected);
      WriteLn(E.Message = 'TLS handshake with localhost failed: the certificate ' + Expected +
        ' is excluded by the trust settings');
    end;
  end;
end;

begin
  var Root := TlsTestRootSha256('default', False);
  var Trust := TTlsTrust.Create;
  Trust.ExcludeCertificate(UpperCase(Root));
  Check(Trust, Root);

  Trust := TTlsTrust.Create;
  Trust.ExcludePublicKey(TlsTestRootSha256('default', True));
  Check(Trust, Root);

  // An exclusion wins over an addition of the same certificate.
  Trust := TTlsTrust.Create;
  Trust.AddCertificates(TlsTestRootPem('default'));
  Trust.ExcludeCertificate(Root);
  Check(Trust, Root);
end.
