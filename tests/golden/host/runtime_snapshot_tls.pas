// puy-test: native-only, tls, test-ext, test-net=native
// The TLS section of TRuntime.Snapshot (docs/spec/stdlib/Puy.Runtime/README.md 5.1) reads the
// process's trust: the OS store (the runner's holds only the test CA), then the certificates
// TTlsTrust.SetDefault adds and excludes (as SHA-256 in lowercase hex, a fingerprint excluded as
// a certificate and as a public key listed once), and a store replaced by certificates or by
// the bundled roots. SnapshotJson gives the same section.
program runtime_snapshot_tls;

uses System.SysUtils, Puy.Runtime, Puy.Net.Tls, TestExt.Tls;

procedure Show(const Title: string);
begin
  var S := TRuntime.Snapshot;
  Write(Title, ': ', S.Tls.Available, ' ', S.Tls.Store, ' added=', Length(S.Tls.Added));
  for var Added in S.Tls.Added do
    Write(' ', Added = TlsTestRootSha256('other', False));
  Write(' excluded=', Length(S.Tls.Excluded));
  WriteLn(' blocklist=', S.Tls.BlocklistVersion <> '', ' files=', Length(S.Tls.BlocklistFiles));
end;

begin
  Show('start');

  var Trust := TTlsTrust.Create;
  Trust.AddCertificates(TlsTestRootPem('other'));
  var Excluded := TlsTestRootSha256('default', False);
  Trust.ExcludeCertificate(UpperCase(Excluded));
  Trust.ExcludePublicKey(Excluded);
  TTlsTrust.SetDefault(Trust);
  Show('added');
  var S := TRuntime.Snapshot;
  WriteLn('excluded: ', S.Tls.Excluded[0] = Excluded);
  WriteLn('json: ', TRuntime.SnapshotJson.Contains('"tls":{"available":true,"store":"os","added":["' +
    TlsTestRootSha256('other', False) + '"],"excluded":["' + Excluded + '"],"blocklist_version":"' +
    S.Tls.BlocklistVersion + '","blocklist_files":[]}'));

  var Replaced := TTlsTrust.Create;
  Replaced.ReplaceWith(TlsTestRootPem('default'));
  TTlsTrust.SetDefault(Replaced);
  Show('replaced');

  var Bundled := TTlsTrust.Create;
  Bundled.ReplaceWithBundled;
  TTlsTrust.SetDefault(Bundled);
  Show('bundled');
end.
