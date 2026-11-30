// puy-test: native-only, tls, test-ext, test-net=native
// Unreadable PEM text and malformed fingerprints are argument errors.
program tls_trust_errors;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

type
  TTrustProc = reference to procedure(const Trust: TTlsTrust);

procedure Check(const Action: TTrustProc);
begin
  var Trust := TTlsTrust.Create;
  try
    Action(Trust);
    WriteLn('no error');
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Check(procedure(const Trust: TTlsTrust) begin Trust.AddCertificates('') end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.AddCertificates('-----BEGIN CERTIFICATE-----' + #10 + 'AAAA' + #10 + '-----END CERTIFICATE-----' + #10) end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.AddCertificates('-----BEGIN CERTIFICATE-----' + #10 + '!!' + #10 + '-----END CERTIFICATE-----' + #10) end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.ReplaceWith('no certificates') end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.ExcludeCertificate('abc') end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.ExcludePublicKey(StringOfChar('g', 64)) end);
  Check(procedure(const Trust: TTlsTrust) begin Trust.ExcludeCertificate(StringOfChar('0', 64)) end);
  // A PEM file may hold several certificates and other blocks.
  Check(procedure(const Trust: TTlsTrust)
    begin
      Trust.AddCertificates('-----BEGIN PRIVATE KEY-----' + #10 + 'AAAA' + #10 + '-----END PRIVATE KEY-----' + #10 +
        TlsTestRootPem('default') + TlsTestRootPem('other'));
    end);
end.
