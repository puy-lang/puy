// puy-test: native-only, tls, test-ext, test-net=native
// Constructors validate PEM, authentication, and ALPN before using the transport.
program TlsServerOptionsErrors;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

const
  // This test-only PKCS#8 key is too small for TLS.
  ShortRsaKey =
    '-----BEGIN PRIVATE KEY-----' + #10 +
    'MIICeAIBADANBgkqhkiG9w0BAQEFAASCAmIwggJeAgEAAoGBAM9Rh49hJihLqqS3' + #10 +
    'CdBXxf+LX6icZkSGiVP/SrDqcBTACCRJ7L8GDO8k/NnIVSPLnzfNUbXPOBLrPXra' + #10 +
    'FoJVZG1pNBVmO+WPTOsW1WjW7/aYMfYsz3xcpHSzGmTyt9GbrsNxPFSb1bUQJLSj' + #10 +
    'tCRIDXuDHfnZoGrOz9k1RgkXuoCzAgMBAAECgYEAoxGw/CFhHx7tWWQzzvHLZsbc' + #10 +
    '9kYW1t2v1ScgO+obQOcPQGP5WQPMVqqUTEUcWuyGDyFrnQMiSxdHo4M5Y0kBlPZ2' + #10 +
    'KBQJw8LKn2AegZCWE7VtiDp9eMZypUEDYNwxc9HE0EMrbRhe/A6ncTBpoxz54Agd' + #10 +
    'lJ5pNnGhxjmDfoiwdbkCQQD3Ea+QnpRTkKvQm8KMzB+uFCZx4xl1z9ddBso8q2Wu' + #10 +
    'lzKbohWp8lV6oAJdRxhBFr74OHViEVXoCyNpwunmXoRlAkEA1tAAcc+EIjPUyVZK' + #10 +
    'eZkpzpU6qogX+QtVRi6IC6YCdX05AM8/joUmBKxU/d8Tu0tvIp/PFqKrOj+O99s4' + #10 +
    'mUVjNwJBAKD9lTjXHC+XhV1ZIVw9Zic4WhS7tkteMyca1YzS4l7xhriC1Tr3/Vr6' + #10 +
    'CJBfUx6Wg7makGJmiWO6Xkj8CQ1jaUECQQCCNFnQomQJBzm3QCKsSfZZTYLd0tgV' + #10 +
    'EJWDkLjNtrZO2LQwlW6EyJgexQZPS2P+Zt7aMduocLkw+U2DVtGbtb9JAkBp0gOm' + #10 +
    'PhcHwbRcRetO02T7NulV+9Jo96GSAaPSV7GPhU+0p2hsAUt9GTRmOMxkNSrLtQt0' + #10 +
    'Hwn+pxwJPKwwKJ25' + #10 +
    '-----END PRIVATE KEY-----' + #10;
  MalformedKey = '-----BEGIN PRIVATE KEY-----' + #10 + 'AAAA' + #10;

procedure CheckServer(Inner: TStream; const Options: TTlsServerOptions);
begin
  try
    var Tls := TTlsStream.CreateServer(Inner, Options, False);
    WriteLn('accepted');
    Tls.Close;
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckClient(Inner: TStream; const Options: TTlsClientOptions);
begin
  try
    var Tls := TTlsStream.Create(Inner, Options, False);
    WriteLn('accepted');
    Tls.Close;
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Inner := TMemoryStream.Create;
  var Options := Default(TTlsServerOptions);
  CheckServer(nil, Options);
  CheckServer(Inner, Options);
  Options.CertificatePem := TlsTestCertificatePem('server');
  CheckServer(Inner, Options);

  var Key := TlsTestPrivateKeyPem('server');
  Options.PrivateKeyPem := Key + Key;
  CheckServer(Inner, Options);
  Options.PrivateKeyPem := MalformedKey;
  CheckServer(Inner, Options);
  Options.PrivateKeyPem := ShortRsaKey;
  CheckServer(Inner, Options);
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('client');
  CheckServer(Inner, Options);
  Options.PrivateKeyPem := Key;

  Options.ClientAuth := TTlsClientAuth.Required;
  CheckServer(Inner, Options);
  Options.ClientTrust := TTlsTrust.Create;
  Options.ClientTrust.ReplaceWithBundled;
  CheckServer(Inner, Options);
  Options.ClientTrust := TTlsTrust.Create;
  CheckServer(Inner, Options);
  Options.ClientTrust.AddCertificates(TlsTestRootPem('default'));
  Options.Alpn := [''];
  CheckServer(Inner, Options);

  Options.ClientAuth := TTlsClientAuth.None;
  Options.ClientTrust := TTlsTrust.Create;
  Options.Alpn := [];
  CheckServer(Inner, Options);

  var Client := Default(TTlsClientOptions);
  Client.ServerName := 'localhost';
  Client.ClientCertificatePem := TlsTestCertificatePem('client');
  CheckClient(Inner, Client);
  Client.ClientPrivateKeyPem := Key;
  CheckClient(Inner, Client);
  Inner.Close;
end.
