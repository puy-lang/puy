// puy-test: native-only, tls, test-ext, test-net=native
// Replacement trusts only the given roots, or only the bundled Mozilla roots.
program tls_trust_replace;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure Check(const Trust: TTlsTrust; const Mode: string);
begin
  var Options := Default(TTlsClientOptions);
  Options.Trust := Trust;
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer(Mode)), Options);
  try
    Tls.Handshake;
    WriteLn(Mode, ': handshake ok');
  except
    on E: ETlsError do WriteLn(Mode, ': ', E.Reason);
  end;
end;

begin
  var Trust := TTlsTrust.Create;
  Trust.ReplaceWith(TlsTestRootPem('other'));
  Check(Trust, 'other-ca');
  Check(Trust, 'echo');

  // Certificates added alongside a replacement are trusted as well.
  Trust.AddCertificates(TlsTestRootPem('default'));
  Check(Trust, 'echo');

  Trust := TTlsTrust.Create;
  Trust.ReplaceWithBundled;
  Check(Trust, 'echo');
  Check(Trust, 'other-ca');
end.
