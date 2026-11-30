// puy-test: native-only, tls, test-ext, test-net=native, test-fs
// AddCertificatesFromFile reads PEM text through the file system; read errors pass through.
program tls_trust_file;

uses System.SysUtils, System.Classes, System.IOUtils, Puy.Net.Tls, TestExt.Tls;

begin
  TFile.WriteAllText('/tmp/other.pem', TlsTestRootPem('other'));
  var Trust := TTlsTrust.Create;
  Trust.AddCertificatesFromFile('/tmp/other.pem');
  var Options := Default(TTlsClientOptions);
  Options.Trust := Trust;
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('other-ca')), Options);
  Tls.Handshake;
  WriteLn('handshake ok');
  try
    Trust.AddCertificatesFromFile('/tmp/missing.pem');
  except
    on E: Exception do WriteLn(E.ClassName);
  end;
end.
