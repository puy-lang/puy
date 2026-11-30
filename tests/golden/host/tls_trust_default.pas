// puy-test: native-only, tls, test-ext, test-net=native
// SetDefault changes the trust of later connections; Default returns an independent copy.
program tls_trust_default;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure Check(const Mode: string; const Trust: TTlsTrust = nil);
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
  var Saved := TTlsTrust.Default;
  var Trust := TTlsTrust.Default;
  Trust.AddCertificates(TlsTestRootPem('other'));
  Check('other-ca');
  TTlsTrust.SetDefault(Trust);
  Check('other-ca');
  Check('echo');

  // Changing the object after SetDefault, or a copy from Default, changes nothing.
  Trust.ExcludeCertificate(TlsTestRootSha256('other', False));
  var Snapshot := TTlsTrust.Default;
  Snapshot.ExcludeCertificate(TlsTestRootSha256('other', False));
  Check('other-ca');

  // A connection's trust applies on top of the process-wide setting.
  var Exclude := TTlsTrust.Create;
  Exclude.ExcludePublicKey(TlsTestRootSha256('default', True));
  Check('echo', Exclude);
  Check('other-ca', Exclude);

  // A connection's replacement drops the certificates the process adds.
  var Replace := TTlsTrust.Create;
  Replace.ReplaceWith(TlsTestRootPem('default'));
  Check('other-ca', Replace);
  Check('echo', Replace);

  TTlsTrust.SetDefault(Saved);
  Check('other-ca');
  try
    TTlsTrust.SetDefault(nil);
  except
    on E: EArgumentNilException do WriteLn(E.Message);
  end;
end.
