// puy-test: native-only, no-net
// A host with no network verifier rejects TTlsStream.Create without I/O.
program tls_no_net;

uses System.SysUtils, System.Classes, Puy.Net.Tls;

const
  {$IFDEF TEST_TLS_PLATFORM_UNAVAILABLE}
  Expected = 'TLS is not available on this platform';
  {$ELSE}
  Expected = 'TLS is not available on this host';
  {$ENDIF}

begin
  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  try
    TTlsStream.Create(TMemoryStream.Create, Options);
  except
    on E: ENotSupportedException do WriteLn(E.Message = Expected);
  end;
end.
